//! Leva os quadros medidos pelo PresentMon do serviço até o app. Só números: o serviço não manda
//! nome de programa nem título de janela.
//!
//! O PresentMon roda enquanto houver app conectado, e um só atende todos.

use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::fps::{Frame, PresentMon, Tracker, end_session, lock};
use crate::link::{self, number};
use crate::model::FpsState;

const PIPE: &str = r"\\.\pipe\CoolheadQuadros";
const SESSION: &str = "coolhead-servico";
/// O serviço e o app podem ser de versões diferentes: este formato não pode mudar.
const MESSAGE_BYTES: usize = 28;
/// Junta os quadros deste tempo num envio só.
const FLUSH: Duration = Duration::from_millis(50);
/// Sem quadros, o serviço ainda diz que está vivo.
const PULSE: Duration = Duration::from_secs(1);
/// Mais velho que isto, o serviço parou de responder.
const FRESH: Duration = Duration::from_secs(4);
/// Quadros esperando por um app lento, uns 4 s a 1000 FPS. Passou disso, ele é desligado: uma
/// lista com buracos daria um FPS errado.
const QUEUE: usize = 4096;
/// Depois de o PresentMon falhar, para não abrir um atrás do outro.
const FAILURE_PULSES: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Message {
    Frame(Frame),
    State(FpsState),
}

impl Message {
    fn encode(self) -> [u8; MESSAGE_BYTES] {
        // Nenhum programa tem o número zero: ele marca o estado.
        let (pid, word, time_ms, frame_ms) = match self {
            Self::Frame(frame) => (frame.pid, frame.swap_chain, frame.time_ms, frame.frame_ms),
            Self::State(FpsState::Ready) => (0, 1, 0.0, 0.0),
            Self::State(_) => (0, 2, 0.0, 0.0),
        };
        let mut bytes = [0; MESSAGE_BYTES];
        bytes[..4].copy_from_slice(&pid.to_le_bytes());
        bytes[4..12].copy_from_slice(&word.to_le_bytes());
        bytes[12..20].copy_from_slice(&time_ms.to_le_bytes());
        bytes[20..].copy_from_slice(&frame_ms.to_le_bytes());
        bytes
    }

    fn decode(bytes: &[u8; MESSAGE_BYTES]) -> Option<Self> {
        let pid = u32::from_le_bytes(bytes[..4].try_into().ok()?);
        let word = u64::from_le_bytes(bytes[4..12].try_into().ok()?);
        Some(match (pid, word) {
            (0, 1) => Self::State(FpsState::Ready),
            (0, 2) => Self::State(FpsState::Failed),
            (0, _) => return None,
            _ => Self::Frame(Frame {
                pid,
                swap_chain: word,
                time_ms: number(bytes, 12)?,
                frame_ms: number(bytes, 20).filter(|ms| *ms > 0.0)?,
            }),
        })
    }
}

type Clients = Arc<Mutex<Vec<(u64, SyncSender<Frame>)>>>;

/// Quem está conectado e o PresentMon que atende todos.
pub struct FrameServer {
    exe: PathBuf,
    clients: Clients,
    running: Mutex<Running>,
}

#[derive(Default)]
struct Running {
    presentmon: Option<PresentMon>,
    last_client: u64,
    closed: bool,
}

/// Lado do serviço.
pub fn serve(exe: PathBuf) -> std::io::Result<Arc<FrameServer>> {
    // Se o serviço caiu da outra vez, a sessão de eventos do Windows ficou aberta.
    end_session(&exe, SESSION);
    let server = Arc::new(FrameServer {
        exe,
        clients: Clients::default(),
        running: Mutex::default(),
    });
    let shared = Arc::clone(&server);
    link::serve(PIPE, 64 * 1024, move |pipe| shared.attend(pipe))?;
    Ok(server)
}

impl FrameServer {
    fn attend(&self, pipe: &File) -> std::io::Result<()> {
        let Some((id, frames)) = self.join() else {
            return tell_failure(pipe);
        };
        let end = send(pipe, &frames, || self.failed());
        self.leave(id);
        match end? {
            End::Failed => tell_failure(pipe),
            End::Dropped => Ok(()),
        }
    }

    /// O primeiro app abre o PresentMon. `None` se ele não abriu.
    fn join(&self) -> Option<(u64, Receiver<Frame>)> {
        let mut running = self.running.lock().unwrap();
        if running.closed {
            return None;
        }
        if running.presentmon.is_none() {
            let clients = Arc::clone(&self.clients);
            running.presentmon = PresentMon::start(&self.exe, SESSION, move |frame| {
                deliver(&clients, frame);
            })
            .ok();
            running.presentmon.as_ref()?;
        }
        running.last_client += 1;
        let (sender, frames) = sync_channel(QUEUE);
        let id = running.last_client;
        self.clients.lock().unwrap().push((id, sender));
        Some((id, frames))
    }

    /// O último app encerra o PresentMon.
    fn leave(&self, id: u64) {
        let mut running = self.running.lock().unwrap();
        let mut clients = self.clients.lock().unwrap();
        clients.retain(|(other, _)| *other != id);
        let empty = clients.is_empty();
        // O PresentMon só termina depois de entregar os últimos quadros.
        drop(clients);
        if empty {
            running.presentmon = None;
        }
    }

    /// O PresentMon saiu sozinho? Todos são desligados e voltam com um novo.
    fn failed(&self) -> bool {
        let mut running = self.running.lock().unwrap();
        let Some(presentmon) = &mut running.presentmon else {
            return true;
        };
        if presentmon.exited().is_none() {
            return false;
        }
        running.presentmon = None;
        // O próximo conta o tempo de outro zero: ninguém pode continuar na mesma conexão.
        self.clients.lock().unwrap().clear();
        true
    }

    /// O serviço vai parar.
    pub fn close(&self) {
        let mut running = self.running.lock().unwrap();
        running.closed = true;
        running.presentmon = None;
    }
}

fn deliver(clients: &Clients, frame: Frame) {
    // Fila cheia ou app que saiu: soltar a fila encerra a conexão.
    clients
        .lock()
        .unwrap()
        .retain(|(_, client)| client.try_send(frame).is_ok());
}

#[derive(Debug, PartialEq)]
enum End {
    Failed,
    /// A fila foi solta: app lento demais, ou o PresentMon trocou.
    Dropped,
}

/// Manda os quadros até o app sair, o PresentMon parar ou a fila ser solta.
fn send(
    mut pipe: impl Write,
    frames: &Receiver<Frame>,
    mut failed: impl FnMut() -> bool,
) -> std::io::Result<End> {
    let mut pulse = Instant::now();
    let mut bytes = Message::State(FpsState::Ready).encode().to_vec();
    loop {
        pipe.write_all(&bytes)?;
        bytes.clear();
        let until = Instant::now() + FLUSH;
        loop {
            match frames.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(frame) => bytes.extend(Message::Frame(frame).encode()),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return Ok(End::Dropped),
            }
        }
        if pulse.elapsed() >= PULSE {
            pulse = Instant::now();
            if failed() {
                return Ok(End::Failed);
            }
            bytes.extend(Message::State(FpsState::Ready).encode());
        }
    }
}

/// Segura o app um pouco antes de tentar de novo, sem ele achar que o serviço sumiu.
fn tell_failure(mut pipe: impl Write) -> std::io::Result<()> {
    for _ in 0..FAILURE_PULSES {
        pipe.write_all(&Message::State(FpsState::Failed).encode())?;
        std::thread::sleep(PULSE);
    }
    Ok(())
}

struct Status {
    /// Quando o serviço falou pela última vez, e o que disse.
    heard: Mutex<Option<(Instant, FpsState)>>,
    needed: AtomicBool,
}

/// Lado do app. Tenta de novo sozinho, então o FPS aparece logo que o serviço é ligado.
pub struct FrameLink(Arc<Status>);

impl FrameLink {
    pub fn new(tracker: &Arc<Mutex<Tracker>>, needed: bool) -> Self {
        Self::to(PIPE, tracker, needed)
    }

    fn to(name: &'static str, tracker: &Arc<Mutex<Tracker>>, needed: bool) -> Self {
        let status = Arc::new(Status {
            heard: Mutex::default(),
            needed: needed.into(),
        });
        let (shared, tracker) = (Arc::downgrade(&status), Arc::downgrade(tracker));
        std::thread::spawn(move || {
            let mut tried: Option<Instant> = None;
            while let Some(status) = shared.upgrade() {
                let wanted = status.needed.load(Ordering::Relaxed);
                drop(status);
                if wanted && tried.is_none_or(|at| at.elapsed() >= link::RETRY) {
                    receive(name, &shared, &tracker);
                    tried = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Self(status)
    }

    pub fn state(&self) -> FpsState {
        match *self.0.heard.lock().unwrap() {
            // Desligado de propósito, vale o que ele disse por último.
            Some((at, state)) if at.elapsed() < FRESH || !self.0.needed.load(Ordering::Relaxed) => {
                state
            }
            _ => FpsState::NeedsPermission,
        }
    }

    pub fn set_needed(&self, needed: bool) {
        if !self.0.needed.swap(needed, Ordering::Relaxed) && needed {
            // Dá tempo de o serviço responder de novo.
            if let Some((at, _)) = &mut *self.0.heard.lock().unwrap() {
                *at = Instant::now();
            }
        }
    }
}

/// Volta quando o serviço para ou quando ninguém mais precisa dos quadros.
fn receive(name: &str, status: &Weak<Status>, tracker: &Weak<Mutex<Tracker>>) {
    let Ok(mut pipe) = link::connect(name) else {
        return;
    };
    let mut bytes = [0; MESSAGE_BYTES];
    // Cada PresentMon conta o tempo do próprio zero. Os quadros continuam de onde o relógio parou,
    // para uma gravação sobreviver se o serviço reiniciar.
    let mut shift = None;
    while pipe.read_exact(&mut bytes).is_ok() {
        let (Some(status), Some(tracker), Some(message)) =
            (status.upgrade(), tracker.upgrade(), Message::decode(&bytes))
        else {
            return;
        };
        if !status.needed.load(Ordering::Relaxed) {
            return;
        }
        let now = Instant::now();
        match message {
            Message::State(state) => *status.heard.lock().unwrap() = Some((now, state)),
            Message::Frame(mut frame) => {
                let mut tracker = lock(&tracker);
                let shift = *shift.get_or_insert_with(|| {
                    tracker
                        .time_ms(now)
                        .map_or(0.0, |current| current - frame.time_ms)
                });
                frame.time_ms += shift;
                tracker.add(frame, now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(time_ms: f64) -> Frame {
        Frame {
            pid: 7,
            swap_chain: 0x1BA_6DC8_2C58,
            time_ms,
            frame_ms: 10.0,
        }
    }

    #[test]
    fn messages_survive_the_trip() {
        for message in [
            Message::Frame(frame(537.2459)),
            Message::State(FpsState::Ready),
            Message::State(FpsState::Failed),
        ] {
            assert_eq!(Message::decode(&message.encode()), Some(message));
        }
        assert_eq!(Message::decode(&[0; MESSAGE_BYTES]), None);
        let mut broken = frame(1.0);
        broken.frame_ms = f64::NAN;
        assert_eq!(Message::decode(&Message::Frame(broken).encode()), None);
    }

    #[test]
    fn a_slow_app_is_disconnected_and_the_others_keep_going() {
        let clients = Clients::default();
        let (slow, slow_frames) = sync_channel(2);
        let (fast, fast_frames) = sync_channel(10);
        clients.lock().unwrap().extend([(1, slow), (2, fast)]);
        for time in 0..5 {
            deliver(&clients, frame(f64::from(time)));
        }
        assert_eq!(clients.lock().unwrap().len(), 1);
        assert_eq!(fast_frames.try_iter().count(), 5);
        assert_eq!(
            send(Vec::new(), &slow_frames, || false).unwrap(),
            End::Dropped
        );
    }

    #[test]
    fn sending_ends_when_presentmon_fails() {
        let (_client, frames) = sync_channel(1);
        assert_eq!(send(Vec::new(), &frames, || true).unwrap(), End::Failed);
    }

    #[test]
    fn frames_arrive_continue_after_a_restart_and_stop_when_not_needed() {
        const NAME: &str = r"\\.\pipe\CoolheadTesteQuadros";
        let connected = Arc::new(Mutex::new(0));
        let count = Arc::clone(&connected);
        link::serve(NAME, 4096, move |mut pipe| {
            *count.lock().unwrap() += 1;
            // Cada conexão recomeça do zero, como um PresentMon novo, e cai depois de 60 quadros.
            for index in 0..60 {
                pipe.write_all(&Message::State(FpsState::Ready).encode())?;
                pipe.write_all(&Message::Frame(frame(f64::from(index) * 10.0)).encode())?;
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        })
        .unwrap();
        let tracker = Arc::new(Mutex::new(Tracker::default()));
        let link = FrameLink::to(NAME, &tracker, true);
        let wait = |what: &str, check: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !check() {
                assert!(start.elapsed() < Duration::from_secs(10), "{what}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let frames = || lock(&tracker).frames_after(7, f64::NEG_INFINITY);
        wait("primeira conexão", &|| frames().len() >= 60);
        assert_eq!(link.state(), FpsState::Ready);
        wait("segunda conexão", &|| frames().len() >= 100);
        assert!(frames().is_sorted_by_key(|(time, _)| *time));

        link.set_needed(false);
        std::thread::sleep(Duration::from_millis(500));
        let before = *connected.lock().unwrap();
        std::thread::sleep(link::RETRY + Duration::from_millis(500));
        assert_eq!(*connected.lock().unwrap(), before);
        assert_eq!(link.state(), FpsState::Ready);
        link.set_needed(true);
        wait("volta", &|| *connected.lock().unwrap() > before);
    }

    #[test]
    fn without_the_service_permission_is_missing() {
        let tracker = Arc::default();
        let link = FrameLink::to(r"\\.\pipe\CoolheadTesteNinguem", &tracker, true);
        assert_eq!(link.state(), FpsState::NeedsPermission);
    }
}
