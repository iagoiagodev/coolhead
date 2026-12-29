//! Partidas: o que o Coolhead mede sozinho em cada jogo e o que a pessoa manda gravar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use pcmon_core::{
    FpsState, Game, PcSetup, RunningApp, Sampler, Session, SessionEnd, SessionStore, Snapshot,
    load_settings, read_system_info, same_program, save_settings,
};
use pcmon_overlay::FrameStats;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::ai::answers::{Privacy, ago};
use crate::alerts::Alerts;
use crate::comparison::{Comparisons, TEST_S};
use crate::game_mode::{GameMode, Named, OpenGame};
use crate::numbers::Numbers;
use crate::panel::Panel;
use crate::tray::Tray;

/// Menos que isso é abrir e fechar, não uma partida.
const SHORTEST_S: f64 = 60.0;
/// Com menos quadros, a média não diz nada.
const FEWEST_FRAMES: u64 = 100;
/// O recorde só compara partidas em que deu tempo de o jogo mostrar o pior dele.
const RECORD_PLAYED_S: f64 = 300.0;
const RECORD_RECORDED_S: f64 = 30.0;
const KEPT: usize = 500;
const FILE: &str = "partidas.json";
/// Pedaços do retrato: ao encher, dois viram um.
const SLICES: usize = 144;
const FIRST_SLICE_MS: f64 = 250.0;
const CLOSING_TRIES: u32 = 6;
/// O título do aviso do Windows só tem 63 letras, e o tempo de jogo precisa caber.
const TITLE_NAME: usize = 45;

/// Pedidos da tela e dos atalhos, cumpridos por quem lê os sensores.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Start { limit_s: Option<f64> },
    Stop,
    Toggle,
    Mark,
    SaveNumbers,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Peak {
    celsius: f64,
    /// Hora, em ms.
    at_ms: u64,
}

impl Peak {
    fn keep(peak: &mut Option<Self>, celsius: Option<f64>, at_ms: u64) {
        if let Some(celsius) = celsius
            && peak.is_none_or(|peak| celsius > peak.celsius)
        {
            *peak = Some(Self { celsius, at_ms });
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Played {
    /// Quando começou, em ms.
    id: u64,
    ended_ms: u64,
    game: Game,
    /// A pessoa mandou gravar. Sem isso, o Coolhead mediu sozinho.
    recorded: bool,
    /// Só o tempo com o jogo na frente.
    duration_s: f64,
    average_fps: Option<f64>,
    low_1pct_fps: Option<f64>,
    /// Só as gravações têm. Falta nas listas de antes da 0.16.
    #[serde(default)]
    note: String,
    cpu: Option<Peak>,
    gpu: Option<Peak>,
    /// Quadro mais lento de cada pedaço, em ms.
    worst: Vec<f32>,
}

impl Played {
    fn from_recording(session: &Session) -> Self {
        let summary = &session.summary;
        let mut slices = Slices::default();
        for ms in &session.frame_ms {
            slices.add(f64::from(*ms));
        }
        let (mut cpu, mut gpu) = (None, None);
        for reading in &session.readings {
            let at_ms = summary.id + (reading.at_s.max(0.0) * 1_000.0) as u64;
            Peak::keep(&mut cpu, reading.cpu_temperature_c, at_ms);
            Peak::keep(&mut gpu, reading.gpu_temperature_c, at_ms);
        }
        Self {
            id: summary.id,
            ended_ms: summary.id + (summary.duration_s * 1_000.0) as u64,
            game: summary.game.clone(),
            recorded: true,
            duration_s: summary.duration_s,
            average_fps: Some(summary.stats.average_fps),
            low_1pct_fps: summary.stats.low_1pct_fps,
            note: summary.note.clone(),
            cpu,
            gpu,
            worst: slices.finish(),
        }
    }

    /// O mesmo jogo tem a mesma chave, com qualquer mistura de maiúsculas no caminho.
    fn key(&self) -> String {
        let path = self.game.path.as_deref().map(Path::to_string_lossy);
        path.map_or_else(|| self.game.name.clone(), |path| path.to_lowercase())
    }

    /// O 1% mais lento, quando esta partida pode entrar na disputa.
    fn for_record(&self) -> Option<f64> {
        let least = if self.recorded {
            RECORD_RECORDED_S
        } else {
            RECORD_PLAYED_S
        };
        self.low_1pct_fps
            .filter(|_| self.duration_s >= least)
            .map(f64::round)
    }
}

/// Uma partida pronta para a tela, da mais nova para a mais antiga.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    #[serde(flatten)]
    played: Played,
    key: String,
    /// O melhor 1% mais lento de antes, que esta partida bateu.
    record_over: Option<f64>,
}

impl Row {
    /// O aviso do Windows, com as mesmas frases do cartão em Jogos (`summary`, em `played.ts`).
    /// `hour` diz a hora de um instante, em ms.
    fn notice(&self, fahrenheit: bool, hour: impl Fn(u64) -> String) -> (String, String) {
        let played = &self.played;
        let heat = |peak: &Peak| {
            let (value, unit) = if fahrenheit {
                (peak.celsius * 1.8 + 32.0, "°F")
            } else {
                (peak.celsius, "°C")
            };
            format!("{} {unit} às {}", value.round(), hour(peak.at_ms))
        };
        let mut parts = vec![match played.average_fps {
            Some(average) => format!("Média {} FPS.", average.round()),
            None => "Sem leitura de FPS.".into(),
        }];
        if let (Some(_), Some(low)) = (played.average_fps, played.low_1pct_fps) {
            parts.push(format!("1% mais lento {}.", low.round()));
        }
        parts.extend(match (&played.gpu, &played.cpu) {
            (Some(gpu), Some(cpu)) if played.average_fps.is_none() => Some(format!(
                "Placa chegou a {} e processador a {}.",
                heat(gpu),
                heat(cpu)
            )),
            (Some(gpu), _) => Some(format!("Placa chegou a {}.", heat(gpu))),
            (None, Some(cpu)) => Some(format!("Processador chegou a {}.", heat(cpu))),
            (None, None) => None,
        });
        if let Some(over) = self.record_over {
            parts.push(format!(
                "Melhor 1% mais lento neste jogo. Antes era {}.",
                over.round()
            ));
        }
        let name: String = played.game.name.chars().take(TITLE_NAME).collect();
        let title = format!("{name}, {}", played_time(played.duration_s));
        (title, parts.join(" "))
    }
}

fn rows(played: &[Played]) -> Vec<Row> {
    let mut best: HashMap<(String, bool), f64> = HashMap::new();
    let mut rows: Vec<Row> = played
        .iter()
        .map(|played| {
            let key = played.key();
            let mut record_over = None;
            if let Some(low) = played.for_record() {
                let best = best.entry((key.clone(), played.recorded)).or_insert(low);
                if low > *best {
                    record_over = Some(std::mem::replace(best, low));
                }
            }
            Row {
                played: played.clone(),
                key,
                record_over,
            }
        })
        .collect();
    rows.reverse();
    rows
}

/// O quadro mais lento de cada pedaço da partida, sem crescer com ela.
struct Slices {
    worst: Vec<f32>,
    slice_ms: f64,
    now_ms: f64,
    now_worst: f64,
}

impl Default for Slices {
    fn default() -> Self {
        Self {
            worst: Vec::new(),
            slice_ms: FIRST_SLICE_MS,
            now_ms: 0.0,
            now_worst: 0.0,
        }
    }
}

impl Slices {
    fn add(&mut self, ms: f64) {
        self.now_ms += ms;
        self.now_worst = self.now_worst.max(ms);
        if self.now_ms < self.slice_ms {
            return;
        }
        if self.worst.len() == SLICES {
            self.worst = self
                .worst
                .chunks(2)
                .map(|pair| pair.iter().copied().fold(0.0, f32::max))
                .collect();
            self.slice_ms *= 2.0;
            if self.now_ms < self.slice_ms {
                return;
            }
        }
        // Um décimo de ms basta para o desenho e deixa o arquivo pequeno.
        self.worst
            .push((self.now_worst * 10.0).round() as f32 / 10.0);
        self.now_ms = 0.0;
        self.now_worst = 0.0;
    }

    fn finish(self) -> Vec<f32> {
        self.worst
    }
}

#[derive(Debug, Clone, Serialize)]
struct NowGame {
    name: String,
    path: PathBuf,
    /// Quanto dura cada gravação deste jogo.
    limit_s: Option<u32>,
    seconds: f64,
    fps: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
struct NowRecording {
    game: String,
    elapsed_s: f64,
    limit_s: Option<f64>,
    marks: usize,
    fps: Option<f64>,
}

/// O que muda a cada segundo.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Now {
    game: Option<NowGame>,
    recording: Option<NowRecording>,
    fps_state: FpsState,
    /// A partida que acabou e ainda não foi fechada na tela.
    finished: Option<u64>,
    /// Por que a última gravação não deu certo.
    problem: Option<String>,
    /// Muda quando a lista ganha uma partida.
    revision: u32,
}

pub struct Sessions {
    file: PathBuf,
    /// As gravações, com todos os quadros.
    pub store: SessionStore,
    shared: Mutex<Shared>,
    orders: Mutex<Sender<Order>>,
}

struct Shared {
    /// Da mais antiga para a mais nova.
    played: Vec<Played>,
    now: Now,
}

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    /// Os jogos das partidas guardadas, sem repetir.
    pub fn known_games(&self) -> Vec<Named> {
        let mut games: Vec<Named> = Vec::new();
        for played in self.lock().played.iter().rev() {
            if let Some(path) = &played.game.path
                && !games.iter().any(|game| same_program(&game.path, path))
            {
                games.push(Named {
                    path: path.clone(),
                    name: played.game.name.clone(),
                });
            }
        }
        games
    }

    fn order(&self, order: Order) {
        let _ = self.orders.lock().unwrap().send(order);
    }

    /// A anotação fica na gravação e na lista.
    pub fn set_note(&self, id: u64, note: &str) -> anyhow::Result<()> {
        self.store.set_note(id, note)?;
        let mut shared = self.lock();
        let mine = |played: &&mut Played| played.recorded && played.id == id;
        if let Some(played) = shared.played.iter_mut().find(mine) {
            note.trim().clone_into(&mut played.note);
        }
        shared.now.revision += 1;
        save_settings(&self.file, &shared.played)
    }

    fn add(&self, played: Played, show: bool) {
        let mut shared = self.lock();
        if show {
            shared.now.finished = Some(played.id);
        }
        shared.now.revision += 1;
        shared.played.push(played);
        shared.played.sort_by_key(|played| played.ended_ms);
        let extra = shared.played.len().saturating_sub(KEPT);
        shared.played.drain(..extra);
        let list = shared.played.clone();
        drop(shared);
        // Sem disco, a lista vale até fechar.
        let _ = save_settings(&self.file, &list);
    }
}

/// Um jogo aberto.
struct Open {
    app: RunningApp,
    name: String,
    started_ms: u64,
    duration_s: f64,
    frames: u64,
    stats: FrameStats,
    slices: Slices,
    /// Instante do último quadro contado, no relógio do medidor.
    counted_ms: f64,
    cpu: Option<Peak>,
    gpu: Option<Peak>,
    /// Já gravou ou tentou gravar: não começa outra sozinho.
    tried: bool,
}

impl Open {
    fn new(app: RunningApp, name: String, now_ms: u64) -> Self {
        Self {
            app,
            name,
            started_ms: now_ms,
            duration_s: 0.0,
            frames: 0,
            stats: FrameStats::default(),
            slices: Slices::default(),
            counted_ms: f64::NEG_INFINITY,
            cpu: None,
            gpu: None,
            tried: false,
        }
    }

    fn add_frames(&mut self, frames: Vec<(f64, f64)>, in_front: bool) {
        for (time, ms) in frames {
            self.counted_ms = time;
            // Atrás de outra janela, muitos jogos desenham devagar de propósito.
            if in_front {
                self.frames += 1;
                self.stats.add(ms);
                self.slices.add(ms);
            }
        }
        if !in_front {
            self.stats.pause();
        }
    }

    fn game(&self) -> Game {
        Game {
            name: self.name.clone(),
            path: Some(self.app.path.clone()),
        }
    }

    fn finish(self, now_ms: u64) -> Option<Played> {
        if self.duration_s < SHORTEST_S {
            return None;
        }
        let measured = self.frames >= FEWEST_FRAMES;
        Some(Played {
            id: self.started_ms,
            ended_ms: now_ms,
            game: self.game(),
            recorded: false,
            duration_s: self.duration_s,
            average_fps: self.stats.average().filter(|_| measured),
            low_1pct_fps: self.stats.low_1().filter(|_| measured),
            note: String::new(),
            cpu: self.cpu,
            gpu: self.gpu,
            worst: if measured {
                self.slices.finish()
            } else {
                Vec::new()
            },
        })
    }
}

/// Fica com a thread dos sensores.
pub struct Watcher {
    app: AppHandle,
    sessions: Arc<Sessions>,
    panel: Arc<Panel>,
    mode: Arc<GameMode>,
    comparisons: Arc<Comparisons>,
    /// O lado do teste quando a gravação começou.
    side: Option<bool>,
    orders: Receiver<Order>,
    pc: Arc<OnceLock<PcSetup>>,
    open: Vec<Open>,
    /// O último jogo que ficou na frente.
    current: Option<u32>,
    last: Instant,
    recording: bool,
}

/// `orders` é o par do que o overlay recebeu, para os atalhos chegarem aqui.
pub fn open(
    app: &AppHandle,
    panel: Arc<Panel>,
    (mode, comparisons): (Arc<GameMode>, Arc<Comparisons>),
    (sender, orders): (Sender<Order>, Receiver<Order>),
) -> anyhow::Result<(Arc<Sessions>, Watcher)> {
    let folder = app.path().app_data_dir()?;
    let file = folder.join(FILE);
    let sessions = Arc::new(Sessions {
        shared: Mutex::new(Shared {
            played: load_settings(&file).unwrap_or_default(),
            now: Now::default(),
        }),
        file,
        store: SessionStore::open(folder.join("gravacoes"))?,
        orders: Mutex::new(sender),
    });
    let pc = Arc::new(OnceLock::new());
    let reading = Arc::clone(&pc);
    std::thread::spawn(move || reading.set(PcSetup::from(&read_system_info())));
    let watcher = Watcher {
        app: app.clone(),
        sessions: Arc::clone(&sessions),
        panel,
        mode,
        comparisons,
        side: None,
        orders,
        pc,
        open: Vec::new(),
        current: None,
        last: Instant::now(),
        recording: false,
    };
    Ok((sessions, watcher))
}

pub fn orders() -> (Sender<Order>, Receiver<Order>) {
    channel()
}

impl Watcher {
    /// Espera cumprindo os pedidos que chegarem.
    pub fn wait(&mut self, time: Duration, sampler: &mut Sampler) {
        let until = Instant::now() + time;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.orders.recv_timeout(left) {
                Ok(order) => {
                    self.obey(order, sampler);
                    self.send(sampler);
                }
                Err(RecvTimeoutError::Timeout) => return,
                Err(RecvTimeoutError::Disconnected) => return std::thread::sleep(left),
            }
        }
    }

    fn obey(&mut self, order: Order, sampler: &mut Sampler) {
        let running = sampler.recording_status();
        match (order, running) {
            (Order::Start { limit_s }, None) => self.start(limit_s, sampler),
            (Order::Toggle, None) => {
                self.look();
                let game = self.current();
                let limit = game.and_then(|open| self.panel.limit_s(&open.app.path));
                self.start(limit.map(f64::from), sampler);
            }
            (Order::SaveNumbers, _) => self.save_numbers(),
            (Order::Stop | Order::Toggle, Some(_)) => sampler.stop_recording(),
            (Order::Mark, Some(status)) => {
                sampler.mark();
                self.panel
                    .flash(format!("Marcado {}", clock(status.elapsed_s)));
            }
            (Order::Start { .. }, Some(_)) | (Order::Stop | Order::Mark, None) => {}
        }
    }

    /// O jogo que está ou esteve por último na frente.
    fn current(&self) -> Option<&Open> {
        self.open.iter().find(|o| Some(o.app.pid) == self.current)
    }

    /// Guarda os números de agora numa imagem, sem a tela do jogo.
    fn save_numbers(&mut self) {
        self.look();
        let game = self.current();
        let (title, view) = self
            .panel
            .numbers(game.map(|open| (open.name.as_str(), &open.stats)));
        let numbers = Numbers {
            title,
            played_s: game.map(|open| open.duration_s),
            view,
        };
        let folder = self.app.path().picture_dir();
        let panel = Arc::clone(&self.panel);
        // Desenhar e gravar no disco não pode atrasar a leitura dos sensores.
        std::thread::spawn(move || {
            let saved = folder
                .map_err(anyhow::Error::from)
                .and_then(|folder| numbers.save(&folder.join("Coolhead")));
            let text = match saved {
                Ok(()) => "Números salvos em Imagens",
                Err(_) => "Não deu para salvar os números",
            };
            panel.flash(text.into());
        });
    }

    fn start(&mut self, limit_s: Option<f64>, sampler: &mut Sampler) {
        self.look();
        let pid = self.current;
        for open in self.open.iter_mut().filter(|o| Some(o.app.pid) == pid) {
            open.tried = true;
        }
        let pc = self.pc.get().cloned().unwrap_or_default();
        let current = self.current();
        // No antes e depois, todas duram o mesmo, também pelo atalho.
        let testing = current.is_some_and(|open| self.comparisons.waits_for(&open.game()));
        let side = testing.then(|| self.comparisons.side()).flatten();
        let limit_s = if testing { Some(TEST_S) } else { limit_s };
        let limit = limit_s.and_then(|limit| Duration::try_from_secs_f64(limit).ok());
        let started = match current {
            Some(open) => sampler
                .start_recording(open.game(), pc, open.app.pid, limit)
                .map_err(|error| error.to_string()),
            None => Err("nenhum jogo aberto".into()),
        };
        self.side = side;
        self.recording = started.is_ok();
        let problem = started.err();
        if problem.is_some() {
            self.panel.flash("Sem gravar: veja o Coolhead".into());
        }
        self.sessions.lock().now.problem = problem;
    }

    /// Descobre o jogo da frente. Devolve o processo quando ele está mesmo na frente agora.
    fn look(&mut self) -> Option<u32> {
        let app = RunningApp::foreground()?;
        let pid = app.pid;
        if pid == std::process::id() {
            return None;
        }
        if !self.open.iter().any(|open| open.app.pid == pid) {
            let name = self.panel.game_name(&app.path)?;
            self.panel.remember(&app.path, &name);
            self.open.push(Open::new(app, name, now_ms()));
            // O resumo da partida anterior dá lugar ao jogo aberto.
            self.sessions.lock().now.finished = None;
        }
        self.current = Some(pid);
        Some(pid)
    }

    /// Há um jogo aberto para medir ou uma gravação em andamento.
    pub fn wants_frames(&self) -> bool {
        self.recording || !self.open.is_empty()
    }

    /// Uma vez por segundo, logo depois de ler os sensores.
    pub fn step(&mut self, snapshot: &Snapshot, sampler: &mut Sampler) {
        let elapsed = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        // A pessoa pode ter acabado de dizer que não é um jogo.
        self.open.retain(|open| !self.panel.refuses(&open.app.path));
        let front = self.look();
        for open in &mut self.open {
            let in_front = front == Some(open.app.pid);
            open.add_frames(
                sampler.frames_after(open.app.pid, open.counted_ms),
                in_front,
            );
            if in_front {
                // Depois de o PC dormir, a volta traria horas que ninguém jogou.
                open.duration_s += elapsed.min(5.0);
                let at_ms = snapshot.timestamp_ms;
                Peak::keep(&mut open.cpu, snapshot.cpu.temperature_c, at_ms);
                let gpu = snapshot.gpus.first().and_then(|gpu| gpu.temperature_c);
                Peak::keep(&mut open.gpu, gpu, at_ms);
            }
        }
        self.close_exited();
        self.record_alone(front, snapshot.fps_state, sampler);
        self.panel.set_playing(!self.open.is_empty());
        let open = self.open.iter().map(|open| OpenGame {
            pid: open.app.pid,
            game: Named {
                path: open.app.path.clone(),
                name: open.name.clone(),
            },
        });
        self.mode.set_open(open.collect());
        if let Some(finished) = sampler.take_finished() {
            self.recording = false;
            self.recorded(finished);
        }
        self.sessions.lock().now.fps_state = snapshot.fps_state;
        self.send(sampler);
    }

    /// Começa a gravar o jogo que a pessoa marcou para gravar ao abrir, uma vez cada vez que abre.
    fn record_alone(&mut self, front: Option<u32>, fps: FpsState, sampler: &mut Sampler) {
        if sampler.recording_status().is_some() {
            return;
        }
        let Some(open) = self.open.iter().find(|o| Some(o.app.pid) == front) else {
            return;
        };
        let ready = match fps {
            FpsState::Off => false,
            FpsState::Ready => open.frames > 0,
            // Tenta uma vez, para a tela dizer por que não gravou.
            FpsState::NeedsPermission | FpsState::Failed => true,
        };
        let path = &open.app.path;
        // No meio do antes e depois, quem diz a hora de gravar é a pessoa.
        if open.tried
            || !ready
            || !self.panel.records(path)
            || self.comparisons.waits_for(&open.game())
        {
            return;
        }
        let limit = self.panel.limit_s(path).map(f64::from);
        self.start(limit, sampler);
    }

    fn close_exited(&mut self) {
        let exited = |open: &mut Open| open.app.has_exited();
        for open in self.open.extract_if(.., exited).collect::<Vec<_>>() {
            if self.current == Some(open.app.pid) {
                self.current = None;
            }
            if let Some(played) = open.finish(now_ms()) {
                let id = played.id;
                self.sessions.add(played, true);
                self.tell(id);
            }
        }
    }

    /// Mostra o resumo da partida num aviso do Windows, se a pessoa não desligou.
    fn tell(&self, id: u64) {
        let (Some(alerts), Some(tray)) = (
            self.app.try_state::<Alerts>(),
            self.app.try_state::<Arc<Tray>>(),
        ) else {
            return;
        };
        if !alerts.after_game() {
            return;
        }
        let rows = rows(&self.sessions.lock().played);
        let mine = |row: &&Row| row.played.id == id && !row.played.recorded;
        if let Some(row) = rows.iter().find(mine) {
            // SAFETY: sem parâmetros.
            let local = unsafe { GetLocalTime() };
            let minute = u64::from(local.wHour) * 60 + u64::from(local.wMinute);
            let now_s = minute * 60 + u64::from(local.wSecond);
            let now = now_ms();
            let (title, text) = row.notice(self.panel.fahrenheit(), |at_ms| {
                hour_ago(now_s, now.saturating_sub(at_ms))
            });
            tray.tell_played(title, text);
        }
    }

    fn recorded(&mut self, finished: anyhow::Result<Session>) {
        let session = match finished {
            Ok(session) => session,
            Err(error) => {
                self.sessions.lock().now.problem = Some(error.to_string());
                self.panel.flash("Nada gravado".into());
                return;
            }
        };
        let tested = self.comparisons.add(&session, self.side.take());
        let played = Played::from_recording(&session);
        self.panel.flash(tested.unwrap_or_else(|| {
            format!(
                "Gravado: {}, média {:.0}",
                short(played.duration_s),
                session.summary.stats.average_fps
            )
        }));
        if let Err(error) = self.sessions.store.save(&session) {
            self.sessions.lock().now.problem = Some(error.to_string());
        }
        // O jogo fechou no meio: quem conta a história é o resumo da partida inteira.
        let shared = self.sessions.lock();
        let told = session.summary.end == SessionEnd::GameClosed
            && shared
                .played
                .iter()
                .any(|other| Some(other.id) == shared.now.finished && other.key() == played.key());
        drop(shared);
        self.sessions.add(played, !told);
    }

    /// Conta para o overlay e para a tela o que está acontecendo.
    fn send(&self, sampler: &Sampler) {
        let status = sampler.recording_status();
        self.panel
            .set_recording(status.as_ref().map(|status| status.elapsed_s));
        let current = self.current();
        let fps = current.and_then(|open| open.stats.fps());
        let game = current.map(|open| NowGame {
            name: open.name.clone(),
            path: open.app.path.clone(),
            limit_s: self.panel.limit_s(&open.app.path),
            seconds: open.duration_s,
            fps,
        });
        let mut shared = self.sessions.lock();
        shared.now.game = game;
        shared.now.recording = status.map(|status| NowRecording {
            game: status.game.name,
            elapsed_s: status.elapsed_s,
            limit_s: status.limit_s,
            marks: status.marks,
            fps,
        });
        let now = shared.now.clone();
        drop(shared);
        let _ = self.app.emit("sessions", now);
    }

    /// A leitura caiu: o medidor volta com o relógio do zero e a gravação se perde.
    pub fn interrupted(&mut self) {
        for open in &mut self.open {
            open.counted_ms = f64::NEG_INFINITY;
            open.stats.pause();
        }
        self.panel.set_recording(None);
        let mut shared = self.sessions.lock();
        shared.now.recording = None;
        if std::mem::take(&mut self.recording) {
            shared.now.problem = Some("a leitura parou no meio da gravação".into());
            drop(shared);
            self.panel.flash("A leitura parou, nada gravado".into());
        }
    }

    /// O app está fechando: salva a gravação e as partidas abertas.
    pub fn close(&mut self, sampler: &mut Sampler) {
        if sampler.recording_status().is_some() {
            sampler.stop_recording();
        }
        if self.recording {
            for _ in 0..CLOSING_TRIES {
                std::thread::sleep(Duration::from_millis(500));
                if sampler.sample().is_err() {
                    break;
                }
                if let Some(finished) = sampler.take_finished() {
                    self.recorded(finished);
                    break;
                }
            }
        }
        for open in std::mem::take(&mut self.open) {
            if let Some(played) = open.finish(now_ms()) {
                self.sessions.add(played, false);
            }
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

/// "2:14" ou "1:02:14".
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// "21:40", há `ago_ms` de agora. `now_s` são os segundos do dia, na hora do PC.
fn hour_ago(now_s: u64, ago_ms: u64) -> String {
    const DAY_S: u64 = 86_400;
    let at = (now_s + DAY_S - ago_ms / 1_000 % DAY_S) % DAY_S;
    format!("{:02}:{:02}", at / 3_600, at / 60 % 60)
}

/// "45 s", "3 min" ou "1 h 12 min".
fn played_time(seconds: f64) -> String {
    let minutes = (seconds.round() as u64 + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, _) => short(seconds),
        (hours, 0) => format!("{hours} h"),
        (hours, rest) => format!("{hours} h {rest} min"),
    }
}

/// "45 s" ou "3 min".
fn short(seconds: f64) -> String {
    let seconds = seconds.round() as u64;
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{} min", (seconds + 30) / 60)
    }
}

/// Quantas partidas uma IA recebe.
const FOR_AI: usize = 30;

/// O que uma IA lê das partidas: números, nome do jogo e anotação, sem caminho de arquivo.
pub fn for_ai(folder: &Path, now_ms: u64, privacy: &Privacy) -> String {
    let played: Vec<Played> = load_settings(&folder.join(FILE)).unwrap_or_default();
    let round = |value: Option<f64>| value.map(|value| value.round() as i64);
    let list: Vec<Value> = rows(&played)
        .into_iter()
        .take(FOR_AI)
        .map(|Row { played, .. }| {
            json!({
                "jogo": privacy.safe(&played.game.name),
                "quando": ago(now_ms.saturating_sub(played.ended_ms)),
                "tipo": if played.recorded { "gravação de um trecho" } else { "partida inteira" },
                "minutos": (played.duration_s / 6.0).round() / 10.0,
                "fps_medio": round(played.average_fps),
                "fps_1_pct_mais_lento": round(played.low_1pct_fps),
                "processador_maxima_c": round(played.cpu.map(|peak| peak.celsius)),
                "placa_de_video_maxima_c": round(played.gpu.map(|peak| peak.celsius)),
                "anotacao": (!played.note.is_empty()).then(|| privacy.safe(&played.note)),
            })
        })
        .collect();
    json!({
        "partidas": list,
        "guardadas": played.len(),
        "aviso": "Compare só o mesmo jogo e o mesmo tipo. Trecho e gráficos diferentes mudam o FPS.",
    })
    .to_string()
}

#[derive(Serialize)]
pub struct SessionsInfo {
    now: Now,
    rows: Vec<Row>,
}

#[tauri::command(async)]
pub fn sessions_info(sessions: State<Arc<Sessions>>) -> SessionsInfo {
    let shared = sessions.lock();
    SessionsInfo {
        now: shared.now.clone(),
        rows: rows(&shared.played),
    }
}

#[tauri::command]
pub fn start_recording(sessions: State<Arc<Sessions>>, limit_s: Option<f64>) {
    sessions.order(Order::Start { limit_s });
}

#[tauri::command]
pub fn stop_recording(sessions: State<Arc<Sessions>>) {
    sessions.order(Order::Stop);
}

/// Fecha o cartão da última partida. Ela continua na lista.
#[tauri::command]
pub fn close_summary(sessions: State<Arc<Sessions>>) {
    sessions.lock().now.finished = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(id: u64, low: f64, duration_s: f64, recorded: bool) -> Played {
        Played {
            id,
            ended_ms: id,
            game: Game {
                name: "Jogo".into(),
                path: Some(PathBuf::from(if id.is_multiple_of(2) {
                    r"C:\Jogo.exe"
                } else {
                    r"c:\jogo.EXE"
                })),
            },
            recorded,
            duration_s,
            average_fps: Some(120.0),
            low_1pct_fps: Some(low),
            note: String::new(),
            cpu: None,
            gpu: None,
            worst: Vec::new(),
        }
    }

    #[test]
    fn a_record_needs_to_beat_an_earlier_game() {
        let list = [
            played(1, 96.0, 400.0, false),
            // Empate depois de arredondar.
            played(2, 96.4, 400.0, false),
            // Curta demais.
            played(3, 140.0, 90.0, false),
            // Gravação só disputa com gravação.
            played(4, 130.0, 60.0, true),
            played(5, 101.0, 400.0, false),
            played(6, 100.0, 400.0, false),
        ];
        let over: Vec<_> = rows(&list).into_iter().map(|row| row.record_over).collect();
        assert_eq!(over, [None, Some(96.0), None, None, None, None]);
    }

    #[test]
    fn the_portrait_keeps_the_slowest_frames_and_stays_small() {
        let mut slices = Slices::default();
        for frame in 0..400_000 {
            slices.add(if frame == 200_000 { 90.0 } else { 7.0 });
        }
        let worst = slices.finish();
        assert!((SLICES / 2..=SLICES).contains(&worst.len()));
        assert_eq!(worst.iter().filter(|ms| **ms == 90.0).count(), 1);
    }

    #[test]
    fn an_ai_reads_the_numbers_and_never_the_path() {
        let folder = std::env::temp_dir().join(format!("coolhead-partidas-{}", std::process::id()));
        let mut noted = played(2, 90.0, 90.0, true);
        noted.note = "Sombras no médio".into();
        let mut list = vec![played(1, 80.0, 400.0, false), noted];
        list[0].average_fps = None;
        save_settings(&folder.join(FILE), &list).unwrap();
        let sent = for_ai(&folder, 60_002, &Privacy::of_user());
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(!sent.to_lowercase().contains(".exe"), "{sent}");
        let sent: Value = serde_json::from_str(&sent).unwrap();
        let first = &sent["partidas"][0];
        assert_eq!(first["anotacao"], "Sombras no médio");
        assert_eq!(first["fps_1_pct_mais_lento"], 90);
        assert_eq!(first["minutos"], 1.5);
        assert_eq!(sent["partidas"][1]["fps_medio"], Value::Null);
    }

    #[test]
    fn the_notice_only_tells_what_was_read() {
        let peak = |celsius, at_ms| Some(Peak { celsius, at_ms });
        let mut row = Row {
            played: Played {
                average_fps: Some(131.6),
                cpu: peak(78.0, 12),
                gpu: peak(74.0, 40),
                ..played(1, 101.2, 4_320.0, false)
            },
            key: String::new(),
            record_over: Some(96.0),
        };
        let told = |row: &Row, fahrenheit| row.notice(fahrenheit, |at| format!("21:{at}"));
        let (title, text) = told(&row, false);
        assert_eq!(title, "Jogo, 1 h 12 min");
        assert_eq!(
            text,
            "Média 132 FPS. 1% mais lento 101. Placa chegou a 74 °C às 21:40. \
             Melhor 1% mais lento neste jogo. Antes era 96."
        );
        row.record_over = None;
        row.played.average_fps = None;
        row.played.low_1pct_fps = None;
        assert_eq!(
            told(&row, false).1,
            "Sem leitura de FPS. Placa chegou a 74 °C às 21:40 e processador a 78 °C às 21:12."
        );
        row.played.gpu = None;
        assert_eq!(
            told(&row, true).1,
            "Sem leitura de FPS. Processador chegou a 172 °F às 21:12."
        );
        row.played.game.name = "ã".repeat(200);
        assert!(told(&row, true).0.encode_utf16().count() < 64);
    }

    #[test]
    fn times_are_short() {
        assert_eq!(hour_ago(600, 900_000), "23:55");
        assert_eq!(hour_ago(78_000, 0), "21:40");
        assert_eq!(
            [45.0, 200.0, 3_600.0, 4_320.0].map(played_time),
            ["45 s", "3 min", "1 h", "1 h 12 min"]
        );
        assert_eq!(clock(134.9), "2:14");
        assert_eq!(clock(3_734.0), "1:02:14");
        assert_eq!([short(45.0), short(200.0)], ["45 s", "3 min"]);
    }
}
