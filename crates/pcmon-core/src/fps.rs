//! FPS e tempo de quadro, medidos pelo Intel PresentMon em um processo separado.
//!
//! O PresentMon precisa de administrador ou do grupo "Performance Log Users". Sem isso, quem o
//! abre é o serviço do Coolhead (`fps_link`).
//! Ele só escuta eventos do Windows: não entra no processo do jogo.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::fps_link::FrameLink;
use crate::model::{FpsSample, FpsState};
use crate::service::{PRESENTMON_HASH, hold};
use crate::session::Recording;

const SESSION: &str = "pcmon";
/// Janela do FPS médio.
const AVERAGE_MS: f64 = 1_000.0;
/// Janela do "1% mais lento". Precisa de muitos quadros para fazer sentido.
const LOW_MS: f64 = 30_000.0;
const LOW_MIN_FRAMES: usize = 100;
/// Sem quadros novos por esse tempo, o programa parou de desenhar.
const STALE: Duration = Duration::from_secs(2);

/// O PresentMon rodando. Ao soltar, ele encerra direito.
pub(crate) struct PresentMon {
    exe: PathBuf,
    session: &'static str,
    child: Child,
    frames: Option<JoinHandle<()>>,
    errors: Option<JoinHandle<String>>,
    /// Se o nosso programa fechar de repente, o Windows encerra o PresentMon junto.
    _job: OwnedHandle,
}

impl PresentMon {
    /// `session` separa quem mede: dois com o mesmo nome derrubariam um ao outro.
    pub fn start(
        exe: &Path,
        session: &'static str,
        mut add: impl FnMut(Frame) + Send + 'static,
    ) -> Result<Self> {
        let mut child = command(exe, session)
            .args(["--output_stdout", "--no_console_stats", "--no_track_input"])
            .args(["--stop_existing_session", "--exclude", "dwm.exe"])
            .args(tracking(has_video_card().unwrap_or(true)))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("abrir {}", exe.display()))?;
        let job = match kill_with_us(&child) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                return Err(error);
            }
        };

        let stdout = child.stdout.take().context("saída do PresentMon")?;
        let mut stderr = child.stderr.take().context("erros do PresentMon")?;
        let frames = std::thread::spawn(move || {
            let mut parser = Parser::default();
            for line in lines(BufReader::new(stdout)) {
                if let Some(frame) = parser.line(&line) {
                    add(frame);
                }
            }
        });
        // Precisa ser lido sempre: um pipe cheio travaria o PresentMon.
        let errors = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = stderr.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });

        Ok(Self {
            exe: exe.to_owned(),
            session,
            child,
            frames: Some(frames),
            errors: Some(errors),
            _job: job,
        })
    }

    /// O motivo, uma única vez, se o PresentMon saiu sozinho.
    pub fn exited(&mut self) -> Option<FpsState> {
        self.child.try_wait().ok()??;
        let errors = self.errors.take()?.join().unwrap_or_default();
        Some(state_after_exit(&errors))
    }
}

impl Drop for PresentMon {
    fn drop(&mut self) {
        // Encerrar pelo próprio PresentMon fecha também a sessão de eventos do Windows.
        if matches!(self.child.try_wait(), Ok(None)) {
            end_session(&self.exe, self.session);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Depois daqui não chega mais quadro nenhum.
        if let Some(frames) = self.frames.take() {
            let _ = frames.join();
        }
    }
}

/// Fecha a sessão de eventos com este nome, até a que sobrou de uma queda.
pub(crate) fn end_session(exe: &Path, session: &str) {
    let _ = command(exe, session)
        .arg("--terminate_existing_session")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// O FPS para o app: do PresentMon daqui, ou do serviço quando falta permissão.
pub struct FpsReader {
    source: Source,
    tracker: Arc<Mutex<Tracker>>,
    state: FpsState,
    needed: bool,
    /// O último programa medido.
    name: Option<(u32, String)>,
}

enum Source {
    /// O arquivo fica preso enquanto ele roda, porque aqui ele pode herdar a permissão do app.
    Here {
        presentmon: PresentMon,
        _file: File,
    },
    Service(FrameLink),
}

impl FpsReader {
    pub fn start(exe: &Path) -> Result<Self> {
        let tracker = Arc::new(Mutex::new(Tracker::default()));
        let shared = Arc::clone(&tracker);
        let file = hold(exe, Some(PRESENTMON_HASH))?;
        let presentmon = PresentMon::start(exe, SESSION, move |frame| {
            lock(&shared).add(frame, Instant::now());
        })?;
        Ok(Self {
            source: Source::Here {
                presentmon,
                _file: file,
            },
            tracker,
            state: FpsState::Ready,
            needed: true,
            name: None,
        })
    }

    pub fn sample(&mut self) -> (FpsState, Option<FpsSample>) {
        match &mut self.source {
            Source::Here { presentmon, .. } => match presentmon.exited() {
                Some(FpsState::NeedsPermission) => {
                    self.state = FpsState::NeedsPermission;
                    self.source = Source::Service(FrameLink::new(&self.tracker, self.needed));
                }
                Some(state) => self.state = state,
                None => {}
            },
            Source::Service(link) => self.state = link.state(),
        }
        if self.state != FpsState::Ready {
            return (self.state, None);
        }
        let sample = lock(&self.tracker).sample(foreground_pid(), Instant::now());
        (self.state, sample.and_then(|sample| self.named(sample)))
    }

    fn named(&mut self, sample: FpsSample) -> Option<FpsSample> {
        if self.name.as_ref().is_none_or(|(pid, _)| *pid != sample.pid) {
            self.name = Some((sample.pid, program_name(sample.pid)?));
        }
        let (_, app) = self.name.clone()?;
        Some(FpsSample { app, ..sample })
    }

    /// Sem ninguém precisando do FPS, larga o serviço, e ele encerra o PresentMon.
    pub fn set_needed(&mut self, needed: bool) {
        self.needed = needed;
        if let Source::Service(link) = &self.source {
            link.set_needed(needed);
        }
    }

    /// Quadros de um programa depois de `after_ms`, no relógio do PresentMon: (instante, duração).
    pub fn frames_after(&self, pid: u32, after_ms: f64) -> Vec<(f64, f64)> {
        lock(&self.tracker).frames_after(pid, after_ms)
    }

    pub fn state(&self) -> FpsState {
        self.state
    }

    pub fn start_recording(&self, recording: Recording) {
        lock(&self.tracker).recording = Some(recording);
    }

    /// Acesso à gravação em andamento, se houver.
    pub fn with_recording<T>(&self, action: impl FnOnce(&mut Recording) -> T) -> Option<T> {
        lock(&self.tracker).recording.as_mut().map(action)
    }

    /// Tira a gravação, junto com o zero do relógio do PresentMon.
    pub fn take_recording(&self) -> Option<(Recording, Option<Instant>)> {
        let mut tracker = lock(&self.tracker);
        let clock = tracker.clock;
        Some((tracker.recording.take()?, clock))
    }
}

fn command(exe: &Path, session: &str) -> Command {
    let mut command = Command::new(exe);
    command
        .args(["--session_name", session])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0);
    command
}

pub(crate) fn lock(tracker: &Mutex<Tracker>) -> MutexGuard<'_, Tracker> {
    tracker.lock().unwrap_or_else(PoisonError::into_inner)
}

fn state_after_exit(errors: &str) -> FpsState {
    if errors.contains("access denied") {
        FpsState::NeedsPermission
    } else {
        FpsState::Failed
    }
}

fn kill_with_us(child: &Child) -> Result<OwnedHandle> {
    // SAFETY: o handle devolvido é novo e só nosso; `limits` vive durante a chamada
    // e o tamanho informado é o dele.
    unsafe {
        let job = CreateJobObjectW(None, None)?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )?;
        AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))?;
        Ok(owned)
    }
}

/// O PresentMon segue cada quadro até a tela, e é assim que ele vê jogos em OpenGL e Vulkan. Sem driver
/// de vídeo (máquina virtual, Windows recém-instalado) esse aviso nunca chega e ele não mostra nada:
/// aí conta os quadros só na saída do programa.
fn tracking(video_card: bool) -> &'static [&'static str] {
    if video_card {
        &[]
    } else {
        &["--no_track_display", "--no_track_gpu"]
    }
}

/// `false` se o Windows desenha tudo pelo processador.
fn has_video_card() -> windows::core::Result<bool> {
    /// O "Microsoft Basic Render Driver", que nem sempre se diz um programa.
    const BASIC_RENDER: (u32, u32) = (0x1414, 0x8C);
    // SAFETY: só lista as placas; os objetos são contados e soltos aqui.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for index in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(index) else {
                break;
            };
            let desc = adapter.GetDesc1()?;
            let software = desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
            if !software && (desc.VendorId, desc.DeviceId) != BASIC_RENDER {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn foreground_pid() -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` vive durante a chamada; janela nula só deixa `pid` em zero.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid
}

/// `None` se o programa já fechou.
fn program_name(pid: u32) -> Option<String> {
    // Vale para qualquer programa, até um que o Windows não deixa abrir.
    let mut system = sysinfo::System::new().ok()?;
    let pid = sysinfo::Pid::from_u32(pid);
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&[pid]),
        false,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    Some(system.process(pid)?.name().to_string_lossy().into_owned())
}

/// Linhas da saída do PresentMon. Nome de programa com acento pode não ser UTF-8 válido.
fn lines(output: impl BufRead) -> impl Iterator<Item = String> {
    output
        .split(b'\n')
        .map_while(Result::ok)
        .map(|line| String::from_utf8_lossy(&line).trim_end().to_owned())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub pid: u32,
    pub swap_chain: u64,
    pub time_ms: f64,
    pub frame_ms: f64,
}

/// As colunas são achadas pelo nome, porque mudam entre versões do PresentMon.
#[derive(Default)]
struct Parser {
    columns: Option<[usize; 4]>,
}

impl Parser {
    fn line(&mut self, line: &str) -> Option<Frame> {
        let fields: Vec<_> = line.split(',').collect();
        let Some([pid, chain, time, between]) = self.columns else {
            let find = |name: &str| fields.iter().position(|field| *field == name);
            self.columns = Some([
                find("ProcessID")?,
                find("SwapChainAddress")?,
                find("TimeInMs")?,
                find("MsBetweenPresents")?,
            ]);
            return None;
        };
        let number = |index: usize| fields.get(index)?.parse::<f64>().ok();
        Some(Frame {
            pid: fields.get(pid)?.parse().ok()?,
            swap_chain: hex(fields.get(chain)?)?,
            time_ms: number(time)?,
            // O primeiro quadro vem como "NA": ainda não há intervalo para medir.
            frame_ms: number(between).filter(|ms| *ms > 0.0)?,
        })
    }
}

/// "0x1BA6DC82C58"
fn hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

struct Chain {
    /// (instante, duração), em ms.
    frames: VecDeque<(f64, f64)>,
    last_seen: Instant,
}

impl Chain {
    /// Duração dos quadros da janela final de `window` ms.
    fn recent(&self, window: f64) -> Vec<f64> {
        let newest = self.frames.back().map_or(0.0, |(time, _)| *time);
        self.frames
            .iter()
            .rev()
            .take_while(|(time, _)| *time > newest - window)
            .map(|(_, frame)| *frame)
            .collect()
    }
}

#[derive(Default)]
pub(crate) struct Tracker {
    /// Um programa pode desenhar em mais de uma superfície.
    chains: HashMap<(u32, u64), Chain>,
    current: Option<u32>,
    /// Quando o relógio do PresentMon marcava zero. O quadro que chegou com menos atraso dá a
    /// melhor estimativa.
    clock: Option<Instant>,
    recording: Option<Recording>,
}

impl Tracker {
    /// Quanto o relógio dos quadros marcaria agora. `None` antes do primeiro.
    pub fn time_ms(&self, now: Instant) -> Option<f64> {
        Some(now.duration_since(self.clock?).as_secs_f64() * 1000.0)
    }

    pub fn add(&mut self, frame: Frame, now: Instant) {
        let zero = now.checked_sub(Duration::from_secs_f64(frame.time_ms.max(0.0) / 1000.0));
        self.clock = [self.clock, zero].into_iter().flatten().min();
        if let Some(recording) = &mut self.recording {
            recording.add_frame(&frame);
        }
        let chain = self
            .chains
            .entry((frame.pid, frame.swap_chain))
            .or_insert_with(|| Chain {
                frames: VecDeque::new(),
                last_seen: now,
            });
        chain.last_seen = now;
        chain.frames.push_back((frame.time_ms, frame.frame_ms));
        while chain
            .frames
            .front()
            .is_some_and(|(time, _)| *time < frame.time_ms - LOW_MS)
        {
            chain.frames.pop_front();
        }
    }

    /// Mede o programa em primeiro plano. Se ele não desenha quadros (por exemplo, o
    /// nosso app aberto no segundo monitor), continua no último jogo medido.
    fn sample(&mut self, foreground: u32, now: Instant) -> Option<FpsSample> {
        self.chains
            .retain(|_, chain| now.duration_since(chain.last_seen) < STALE);
        let draws = |pid: u32| self.chains.keys().any(|(owner, _)| *owner == pid);
        self.current = [Some(foreground), self.current]
            .into_iter()
            .flatten()
            .find(|pid| draws(*pid));
        let pid = self.current?;

        let (chain, recent) = self.busiest(pid)?;
        let frame_time_ms = recent.iter().sum::<f64>() / recent.len() as f64;
        Some(FpsSample {
            // O rastreador só conhece números.
            app: String::new(),
            pid,
            fps: 1000.0 / frame_time_ms,
            frame_time_ms,
            low_1pct_fps: slowest_fps(chain.recent(LOW_MS), 100, LOW_MIN_FRAMES),
        })
    }

    /// A superfície com mais quadros no último segundo, e eles.
    fn busiest(&self, pid: u32) -> Option<(&Chain, Vec<f64>)> {
        self.chains
            .iter()
            .filter(|((owner, _), _)| *owner == pid)
            .map(|(_, chain)| (chain, chain.recent(AVERAGE_MS)))
            .max_by_key(|(_, recent)| recent.len())
    }

    pub fn frames_after(&self, pid: u32, after_ms: f64) -> Vec<(f64, f64)> {
        self.busiest(pid).map_or_else(Vec::new, |(chain, _)| {
            let known = chain.frames.partition_point(|(time, _)| *time <= after_ms);
            chain.frames.range(known..).copied().collect()
        })
    }
}

/// FPS médio dos quadros mais lentos: um a cada `one_in`.
pub fn slowest_fps(mut frames: Vec<f64>, one_in: usize, minimum: usize) -> Option<f64> {
    if frames.len() < minimum {
        return None;
    }
    frames.sort_unstable_by(|a, b| b.total_cmp(a));
    let slowest = &frames[..frames.len() / one_in];
    Some(1000.0 * slowest.len() as f64 / slowest.iter().sum::<f64>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saída real do PresentMon 2.6.1 para a gravação oficial `Tests/Gold/test_case_2.etl`.
    const REAL_OUTPUT: &[u8] = include_bytes!("../tests/presentmon-2.6.1-test-case-2.txt");

    fn frame(pid: u32, chain: u64, time_ms: f64, frame_ms: f64) -> Frame {
        Frame {
            pid,
            swap_chain: chain,
            time_ms,
            frame_ms,
        }
    }

    #[test]
    fn real_output_is_parsed() {
        let mut parser = Parser::default();
        let frames: Vec<_> = lines(REAL_OUTPUT)
            .filter_map(|line| parser.line(&line))
            .collect();
        assert_eq!(
            frames[0],
            Frame {
                pid: 10016,
                swap_chain: 0x1BA_6DC8_2C58,
                time_ms: 537.2459,
                frame_ms: 7.0252,
            }
        );
        assert!(frames.len() > 10);
    }

    /// Sem permissão, o motivo tem que chegar até aqui; com permissão, ele fica medindo.
    #[test]
    fn real_presentmon_measures_or_asks_for_permission() {
        let exe = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../third_party/presentmon/PresentMon-2.6.1-x64.exe"
        );
        let mut reader = FpsReader::start(Path::new(exe)).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let (state, _) = reader.sample();
        assert!(matches!(state, FpsState::Ready | FpsState::NeedsPermission));
    }

    #[test]
    fn average_and_low_come_from_frame_times() {
        let (mut tracker, now) = (Tracker::default(), Instant::now());
        // 198 quadros de 10 ms e 2 de 50 ms, estes fora do último segundo.
        let mut time = 0.0;
        for index in 0..200 {
            let ms = if index < 2 { 50.0 } else { 10.0 };
            time += ms;
            tracker.add(frame(1, 1, time, ms), now);
        }
        let sample = tracker.sample(1, now).unwrap();
        assert!((sample.fps - 100.0).abs() < 0.001);
        assert!((sample.frame_time_ms - 10.0).abs() < 0.001);
        assert!((sample.low_1pct_fps.unwrap() - 20.0).abs() < 0.001);
    }

    #[test]
    fn a_program_is_named_by_its_number() {
        let own = std::env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(program_name(std::process::id()), Some(own));
        assert_eq!(program_name(u32::MAX), None);
    }

    #[test]
    fn low_needs_enough_frames() {
        let frames = vec![10.0; LOW_MIN_FRAMES - 1];
        assert_eq!(slowest_fps(frames, 100, LOW_MIN_FRAMES), None);
    }

    #[test]
    fn keeps_the_game_when_focus_leaves_and_drops_it_when_it_stops() {
        let (mut tracker, start) = (Tracker::default(), Instant::now());
        tracker.add(frame(1, 1, 10.0, 10.0), start);
        tracker.add(frame(2, 1, 10.0, 20.0), start);
        assert_eq!(tracker.sample(9, start), None);
        assert_eq!(tracker.sample(1, start).unwrap().pid, 1);
        assert_eq!(tracker.sample(9, start).unwrap().pid, 1);
        assert_eq!(tracker.sample(2, start).unwrap().pid, 2);
        assert_eq!(tracker.sample(2, start + STALE), None);
    }

    #[test]
    fn busiest_surface_wins() {
        let (mut tracker, now) = (Tracker::default(), Instant::now());
        tracker.add(frame(1, 1, 100.0, 100.0), now);
        tracker.add(frame(1, 2, 90.0, 10.0), now);
        tracker.add(frame(1, 2, 100.0, 10.0), now);
        assert!((tracker.sample(1, now).unwrap().fps - 100.0).abs() < 0.001);
        assert_eq!(tracker.frames_after(1, 90.0), [(100.0, 10.0)]);
        assert_eq!(tracker.frames_after(1, f64::NEG_INFINITY).len(), 2);
        assert!(tracker.frames_after(2, 0.0).is_empty());
    }

    #[test]
    fn denied_access_is_a_permission_problem() {
        let denied = "error: failed to start trace session: access denied.";
        assert_eq!(state_after_exit(denied), FpsState::NeedsPermission);
        assert_eq!(state_after_exit(""), FpsState::Failed);
    }
}
