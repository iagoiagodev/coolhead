//! O overlay no app: escolhas salvas, atalhos e a thread que põe e tira o painel dos jogos.
//!
//! Só entra em jogo que a pessoa ligou na lista, e só com o overlay ligado. Com uma janela
//! escolhida, o overlay vai para cima dela e não entra em programa nenhum.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pcmon_core::{
    AppKind, AppSample, AppWindow, AppsReader, BindingStates, Bindings, FpsState, Hotkey,
    HotkeyAction, HotkeyState, Hotkeys, RunningApp, Snapshot, default_hotkeys, layout_key_names,
    load_settings, same_program, save_settings,
};
use pcmon_overlay::{
    FrameStats, MemoryReadings, Metric, Notice, PanelConfig, PanelState, PanelStyle, PanelWriter,
    PartReadings, Position, Protected, Readings, Unsupported, View, anti_cheat_in_game,
    anti_cheat_on_pc, attach, view,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::exe_picker;
use crate::floating::{self, Size};
use crate::sessions::{Order, clock};

const TICK: Duration = Duration::from_secs(1);
const CHECK_ANTI_CHEAT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(3);
const TRIES: u32 = 3;
/// Um jogo pode levar meio minuto até carregar o DirectX ou o Vulkan.
const TRIES_GRAPHICS: u32 = 10;
/// Com o jogo na frente e sem desenhar nada até aqui, ele não desenha de um jeito que sabemos acompanhar.
const DRAWING_LIMIT: Duration = Duration::from_secs(15);
/// Por quanto tempo a tela mostra "Zerado há 3 s".
const RESET_NOTE: Duration = Duration::from_secs(8);
/// Por quanto tempo a tela mostra que a janela escolhida tem anti-cheat.
const REFUSED_NOTE: Duration = Duration::from_secs(8);
/// Por quanto tempo o overlay mostra um recado como "Marcado 2:14".
const FLASH: Duration = Duration::from_secs(2);
/// Sem quadros novos por esse tempo, a janela parou de desenhar.
const NO_FRAMES: Duration = Duration::from_secs(2);
/// Por quanto tempo o overlay avisa que uma peça esquentou.
const HOT_NOTE: Duration = Duration::from_secs(10);
/// Só depois de esfriar isto a peça pode avisar de novo.
const COOLED_C: f64 = 3.0;
/// O maior tempo de gravação que um jogo pode guardar.
const LONGEST_S: u32 = 2 * 60 * 60;
/// Só os atalhos que já fazem alguma coisa.
const ACTIONS: [HotkeyAction; 7] = [
    HotkeyAction::TogglePanel,
    HotkeyAction::PanelStyle,
    HotkeyAction::PickWindow,
    HotkeyAction::ResetStats,
    HotkeyAction::ToggleRecording,
    HotkeyAction::Mark,
    HotkeyAction::SaveNumbers,
];

fn first_hotkeys() -> Bindings {
    let mut hotkeys = default_hotkeys();
    hotkeys.retain(|(action, _)| ACTIONS.contains(action));
    hotkeys
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedGame {
    path: PathBuf,
    name: String,
    /// O overlay neste jogo.
    on: bool,
    /// A pessoa disse que não é um jogo.
    #[serde(default)]
    not_game: bool,
    /// Gravar sozinho quando ele abrir.
    #[serde(default)]
    record: bool,
    /// Quanto dura cada gravação. `None` até a pessoa parar.
    #[serde(default)]
    limit_s: Option<u32>,
    #[serde(default = "yes")]
    warn_hot: bool,
}

fn yes() -> bool {
    true
}

impl SavedGame {
    fn new(path: PathBuf, name: String) -> Self {
        Self {
            path,
            name,
            on: false,
            not_game: false,
            record: false,
            limit_s: None,
            warn_hot: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: bool,
    config: PanelConfig,
    games: Vec<SavedGame>,
    hotkeys: Bindings,
    /// Fora de jogo, só o atalho da janela em foco fica com o Coolhead.
    hotkeys_in_game: bool,
    /// O Compacto já passou para a lista nova. Falta nos arquivos de antes dela.
    #[serde(default)]
    compact_renewed: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            on: false,
            config: PanelConfig::default(),
            games: Vec::new(),
            hotkeys: first_hotkeys(),
            hotkeys_in_game: true,
            compact_renewed: true,
        }
    }
}

impl Saved {
    fn read(path: &Path) -> Self {
        let mut saved: Self = load_settings(path).unwrap_or_default();
        saved.config = saved.config.normalized();
        if !saved.compact_renewed {
            saved.config.renew_compact();
            saved.compact_renewed = true;
        }
        saved.hotkeys.retain(|(action, _)| ACTIONS.contains(action));
        // Quem já usava o app também ganha os atalhos novos, se as teclas estiverem livres.
        for (action, keys) in first_hotkeys() {
            let used =
                |(other, chosen): &(HotkeyAction, Hotkey)| *other == action || *chosen == keys;
            if !saved.hotkeys.iter().any(used) {
                saved.hotkeys.push((action, keys));
            }
        }
        saved
    }

    fn game(&self, path: &Path) -> Option<&SavedGame> {
        self.games
            .iter()
            .find(|game| same_program(&game.path, path))
    }

    fn is_on(&self, path: &Path) -> bool {
        self.game(path).is_some_and(|game| game.on)
    }

    /// O jogo na lista, posto agora se ainda não estava.
    fn game_mut(&mut self, path: PathBuf, name: String) -> &mut SavedGame {
        let known = |game: &SavedGame| same_program(&game.path, &path);
        let index = self.games.iter().position(known).unwrap_or_else(|| {
            self.games.push(SavedGame::new(path, name));
            self.games.len() - 1
        });
        &mut self.games[index]
    }

    fn refuses(&self, path: &Path) -> bool {
        self.game(path).is_some_and(|game| game.not_game)
    }

    fn turn_off(&mut self, path: &Path) {
        for game in &mut self.games {
            game.on &= !same_program(&game.path, path);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Situation {
    Off,
    NoGames,
    Waiting,
    Opening,
    Showing,
    /// Anti-cheat no jogo.
    Protected,
    /// Anti-cheat ativo no PC, talvez de outro jogo.
    PcProtected,
    NoGraphics,
    Bits32,
    /// As regras do jogo só deixam o overlay por cima.
    OnlyAbove,
    Failed,
}

impl Situation {
    /// Por dentro não dá, mas por cima da janela, sem entrar no jogo, sim.
    fn works_above(self) -> bool {
        matches!(self, Self::NoGraphics | Self::Bits32 | Self::OnlyAbove)
    }
}

#[derive(Debug, Clone, Serialize)]
struct Status {
    situation: Situation,
    game: Option<String>,
    path: Option<PathBuf>,
}

/// Janela que a pessoa escolheu. Vale até ela fechar e não fica salva.
struct Chosen {
    window: Arc<AppWindow>,
    name: String,
    /// Veio de um jogo ligado na lista em que o overlay não entra: acompanha a chave dele.
    from_game: bool,
    stats: FrameStats,
    /// Instante do último quadro contado, no relógio do PresentMon.
    counted_ms: f64,
    last_frame: Instant,
    fps: FpsState,
    size: Option<Size>,
    room: Size,
}

impl Shared {
    /// O recado do overlay agora.
    fn notice(&self) -> Option<Notice> {
        let flash = self.flash.as_ref().filter(|(_, at)| at.elapsed() < FLASH);
        if let Some((text, _)) = flash {
            return Some(Notice {
                text: text.clone(),
                recording: false,
            });
        }
        if let Some(text) = self.heat() {
            return Some(Notice {
                text,
                recording: false,
            });
        }
        self.recording.map(|started| Notice {
            text: format!("Gravando {}", clock(started.elapsed().as_secs_f64())),
            recording: true,
        })
    }

    /// A peça que acabou de chegar ao limite, se este jogo avisa.
    fn heat(&self) -> Option<String> {
        let game = self.saved.game(self.status.path.as_deref()?)?;
        if !game.warn_hot {
            return None;
        }
        let parts = [
            ("Placa de vídeo", &self.readings.gpu, self.hot[1]),
            ("Processador", &self.readings.cpu, self.hot[0]),
        ];
        parts.into_iter().find_map(|(name, part, since)| {
            since.filter(|since| since.elapsed() < HOT_NOTE)?;
            let celsius = part.temperature_c?;
            Some(if self.saved.config.fahrenheit {
                format!("{name} a {:.0}°F", celsius * 1.8 + 32.0)
            } else {
                format!("{name} a {celsius:.0}°")
            })
        })
    }

    /// Guarda as leituras e desde quando cada peça está no limite.
    fn read(&mut self, readings: Readings) {
        for (since, part) in self.hot.iter_mut().zip([&readings.cpu, &readings.gpu]) {
            let cooled = |limit: f64| part.temperature_c.is_none_or(|now| now <= limit - COOLED_C);
            if part.is_hot() {
                since.get_or_insert_with(Instant::now);
            } else if part.temperature_max_c.is_none_or(cooled) {
                *since = None;
            }
        }
        self.readings = readings;
    }

    /// Há um jogo ou uma janela com o overlay, então todos os atalhos valem.
    fn in_use(&self) -> bool {
        self.playing || self.chosen.is_some() || self.in_game.is_some()
    }

    /// O overlay vai para esta janela. Se ela já teve o overlay, as contas continuam.
    fn put_on(&mut self, window: AppWindow, name: String, from_game: bool) {
        let same = |chosen: &mut Chosen| chosen.window.id() == window.id();
        if let Some(chosen) = &mut self.chosen
            && same(chosen)
        {
            chosen.from_game &= from_game;
            return;
        }
        let known = self.rested.take_if(same);
        self.rest();
        self.chosen = Some(match known {
            Some(known) => Chosen {
                from_game,
                last_frame: Instant::now(),
                ..known
            },
            None => {
                self.reset_at = None;
                Chosen {
                    window: Arc::new(window),
                    name,
                    from_game,
                    stats: FrameStats::default(),
                    counted_ms: f64::NEG_INFINITY,
                    last_frame: Instant::now(),
                    fps: FpsState::Ready,
                    size: None,
                    room: Size::default(),
                }
            }
        });
    }

    /// Tira o overlay da janela e guarda as contas dela.
    fn rest(&mut self) {
        if let Some(mut chosen) = self.chosen.take() {
            chosen.stats.pause();
            self.rested = Some(chosen);
        }
    }
}

/// Janela que não pode ter o overlay.
struct Refused {
    name: String,
    path: PathBuf,
    at: Instant,
}

struct Shared {
    saved: Saved,
    unsaved: bool,
    readings: Readings,
    /// Desde quando o processador e a placa estão no limite.
    hot: [Option<Instant>; 2],
    reset: u32,
    reset_at: Option<Instant>,
    /// Como estavam da última vez que todos foram pedidos ao Windows.
    hotkeys: BindingStates,
    /// Os atalhos que estão com o Coolhead agora: todos, ou só o da janela em foco.
    all_hotkeys: Option<bool>,
    /// A pessoa está escolhendo teclas.
    capturing: bool,
    /// Há um jogo aberto.
    playing: bool,
    status: Status,
    retry: bool,
    chosen: Option<Chosen>,
    /// A última janela que ficou sem o overlay. Se ele voltar para ela, as contas continuam.
    rested: Option<Chosen>,
    refused: Option<Refused>,
    /// Jogo que está com o overlay por dentro.
    in_game: Option<u32>,
    /// Quando a gravação começou.
    recording: Option<Instant>,
    flash: Option<(String, Instant)>,
}

pub struct Panel {
    file: PathBuf,
    shared: Mutex<Shared>,
    hotkeys: Mutex<Option<Hotkeys>>,
    /// Uma troca de atalhos por vez, da leitura das escolhas até o Windows responder.
    changing: Mutex<()>,
    apps: Mutex<Apps>,
    wake: Sender<()>,
    /// Acorda a thread que abre a janela do overlay.
    open: Sender<()>,
    orders: Sender<Order>,
}

#[derive(Default)]
struct Apps {
    reader: Option<AppsReader>,
    /// O que a pessoa disse que é ou não é jogo.
    choices: Vec<(PathBuf, bool)>,
    /// Procurar nas pastas a cada atualização da lista seria desperdício.
    protected: HashMap<PathBuf, bool>,
}

impl Apps {
    fn reader(&mut self) -> anyhow::Result<&mut AppsReader> {
        let reader = match self.reader.take() {
            Some(reader) => reader,
            None => {
                let mut reader = AppsReader::new()?;
                for (path, is_game) in &self.choices {
                    reader.library.choose(path, *is_game);
                }
                reader
            }
        };
        Ok(self.reader.insert(reader))
    }

    fn choose(&mut self, path: &Path, is_game: bool) {
        if let Some(reader) = &mut self.reader {
            reader.library.choose(path, is_game);
        }
        self.choices.push((path.to_owned(), is_game));
    }

    fn is_protected(&mut self, path: &Path) -> bool {
        *self
            .protected
            .entry(path.to_owned())
            .or_insert_with(|| anti_cheat_in_game(path).is_some())
    }
}

/// O que a tela mostra.
#[derive(Clone, Serialize)]
pub struct Info {
    on: bool,
    config: PanelConfig,
    view: View,
    status: Status,
    /// Há quantos segundos as contas foram zeradas, enquanto for novidade.
    reset_seconds: Option<u64>,
    hotkeys: Vec<HotkeyInfo>,
    hotkeys_in_game: bool,
    window: Option<ChosenInfo>,
}

#[derive(Clone, Serialize)]
struct ChosenInfo {
    name: String,
    from_game: bool,
    /// Por que não há FPS. `None` quando há, ou enquanto ainda pode aparecer.
    no_fps: Option<NoFps>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum NoFps {
    NeedsPermission,
    /// Navegadores e muitos programas não mostram os quadros ao Windows.
    NoFrames,
    Failed,
}

/// O que a janela do overlay desenha.
#[derive(Clone, Serialize)]
pub struct Floating {
    view: View,
    config: PanelConfig,
    /// Tempo dos últimos quadros, em ms.
    chart: Vec<f32>,
    room: Size,
}

#[derive(Serialize)]
pub struct WindowInfo {
    id: isize,
    name: String,
    title: String,
    game: bool,
    protected: bool,
    chosen: bool,
}

#[derive(Clone, Serialize)]
struct HotkeyInfo {
    action: HotkeyAction,
    hotkey: Option<Hotkey>,
    state: Option<HotkeyState>,
}

#[derive(Serialize)]
pub struct GameInfo {
    path: PathBuf,
    name: String,
    on: bool,
    protected: bool,
    /// `false`: programa aberto que não parece jogo.
    game: bool,
}

/// Um programa aberto agora.
#[derive(Serialize)]
pub struct Program {
    #[serde(flatten)]
    app: AppSample,
    /// A pessoa disse que não é um jogo.
    refused: bool,
}

/// Um jogo da lista da pessoa.
#[derive(Serialize)]
pub struct MyGame {
    path: PathBuf,
    name: String,
    /// A mesma das partidas.
    key: String,
    /// `false`: a pessoa tirou da lista.
    game: bool,
    /// O arquivo ainda está no PC.
    exists: bool,
}

/// Os ajustes de um jogo.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct GameOptions {
    on: bool,
    record: bool,
    limit_s: Option<u32>,
    warn_hot: bool,
}

#[derive(Serialize)]
pub struct GameOptionsInfo {
    #[serde(flatten)]
    options: GameOptions,
    protected: bool,
}

impl Panel {
    /// Abre a thread do overlay e registra os atalhos.
    pub fn start(
        app: AppHandle,
        file: PathBuf,
        dll: PathBuf,
        orders: Sender<Order>,
        closing: Arc<AtomicBool>,
    ) -> (Arc<Self>, JoinHandle<()>) {
        let (wake, wakes) = channel();
        let (open, opens) = channel();
        let panel = Arc::new(Self::new(file, wake, open, orders));
        let bindings = panel.lock().saved.hotkeys.clone();
        let (floating, handle) = (Arc::clone(&panel), app.clone());
        std::thread::spawn(move || floating::run(&handle, &floating, &opens));
        let pressed = Arc::clone(&panel);
        if let Ok(hotkeys) = Hotkeys::start(move |action| press(&pressed, action)) {
            if let Ok(states) = hotkeys.set(bindings) {
                let mut shared = panel.lock();
                shared.hotkeys = states;
                shared.all_hotkeys = Some(true);
            }
            *panel.hotkeys.lock().unwrap() = Some(hotkeys);
        }
        let shared = Arc::clone(&panel);
        let thread = std::thread::spawn(move || run(&app, &shared, &dll, &wakes, &closing));
        (panel, thread)
    }

    fn new(file: PathBuf, wake: Sender<()>, open: Sender<()>, orders: Sender<Order>) -> Self {
        let saved = Saved::read(&file);
        let choices = saved.games.iter();
        let choices = choices.map(|game| (game.path.clone(), !game.not_game));
        Self {
            apps: Mutex::new(Apps {
                choices: choices.collect(),
                ..Default::default()
            }),
            shared: Mutex::new(Shared {
                saved,
                unsaved: false,
                readings: Readings::default(),
                hot: [None; 2],
                reset: 0,
                reset_at: None,
                hotkeys: Vec::new(),
                all_hotkeys: None,
                capturing: false,
                playing: false,
                status: Status {
                    situation: Situation::Off,
                    game: None,
                    path: None,
                },
                retry: false,
                chosen: None,
                rested: None,
                refused: None,
                in_game: None,
                recording: None,
                flash: None,
            }),
            file,
            hotkeys: Mutex::default(),
            changing: Mutex::default(),
            wake,
            open,
            orders,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    /// Acorda a thread do overlay para a mudança valer na hora.
    pub fn wake(&self) {
        let _ = self.wake.send(());
    }

    pub fn set_readings(&self, snapshot: Option<&Snapshot>) {
        let mut shared = self.lock();
        shared.read(snapshot.map(readings).unwrap_or_default());
        if snapshot.is_none() {
            let shared = &mut *shared;
            for chosen in shared.chosen.iter_mut().chain(&mut shared.rested) {
                // O medidor vai abrir de novo, com o relógio do zero.
                chosen.counted_ms = f64::NEG_INFINITY;
                chosen.stats.pause();
            }
        }
    }

    /// Há uma janela escolhida para mostrar o FPS.
    pub fn wants_frames(&self) -> bool {
        self.lock().chosen.is_some()
    }

    /// Conta os quadros da janela escolhida. `frames` recebe o processo e o último instante já
    /// contado.
    pub fn add_frames(&self, fps: FpsState, frames: impl FnOnce(u32, f64) -> Vec<(f64, f64)>) {
        let mut shared = self.lock();
        let Some(chosen) = &mut shared.chosen else {
            return;
        };
        chosen.fps = fps;
        for (time, ms) in frames(chosen.window.pid(), chosen.counted_ms) {
            chosen.stats.add(ms);
            chosen.counted_ms = time;
            chosen.last_frame = Instant::now();
        }
        if chosen.last_frame.elapsed() >= NO_FRAMES {
            chosen.stats.pause();
        }
    }

    /// `elapsed_s` é há quanto tempo está gravando.
    pub fn set_recording(&self, elapsed_s: Option<f64>) {
        let started = elapsed_s.and_then(|elapsed| {
            Instant::now().checked_sub(Duration::try_from_secs_f64(elapsed).ok()?)
        });
        let mut shared = self.lock();
        let changed = shared.recording.is_some() != started.is_some();
        shared.recording = started;
        drop(shared);
        if changed {
            self.wake();
        }
    }

    /// Mostra um recado no overlay por 2 segundos.
    pub fn flash(&self, text: String) {
        self.lock().flash = Some((text, Instant::now()));
        self.wake();
    }

    /// O nome, se for um jogo: a pessoa pôs na lista do overlay ou o Windows conhece como jogo.
    pub fn game_name(&self, path: &Path) -> Option<String> {
        if let Some(game) = self.lock().saved.game(path) {
            return (!game.not_game).then(|| game.name.clone());
        }
        // A lista de programas pode estar sendo feita agora: fica para a próxima leitura.
        let mut apps = self.apps.try_lock().ok()?;
        let library = &mut apps.reader().ok()?.library;
        (library.kind(path) == AppKind::Game).then(|| library.name(path))
    }

    /// Um jogo reconhecido entra na lista da pessoa sozinho.
    pub fn remember(&self, path: &Path, name: &str) {
        if self.lock().saved.game(path).is_none() {
            self.change(|saved| {
                saved.game_mut(path.to_owned(), name.to_owned());
            });
        }
    }

    /// A pessoa disse que não é um jogo.
    pub fn refuses(&self, path: &Path) -> bool {
        self.lock().saved.refuses(path)
    }

    /// Quanto dura cada gravação deste jogo.
    pub fn limit_s(&self, path: &Path) -> Option<u32> {
        self.lock().saved.game(path)?.limit_s
    }

    /// Este jogo grava sozinho quando abre.
    pub fn records(&self, path: &Path) -> bool {
        let shared = self.lock();
        shared.saved.game(path).is_some_and(|game| game.record)
    }

    /// Com um jogo aberto, todos os atalhos valem.
    pub fn set_playing(&self, playing: bool) {
        let mut shared = self.lock();
        let changed = shared.playing != playing;
        shared.playing = playing;
        drop(shared);
        if changed {
            self.wake();
        }
    }

    /// Todos os números de agora, já em texto, e de quem são. Sem jogo aberto, os da janela com o
    /// overlay.
    pub fn numbers(&self, game: Option<(&str, &FrameStats)>) -> (Option<String>, View) {
        let shared = self.lock();
        let chosen = shared.chosen.as_ref();
        let of = game.or_else(|| chosen.map(|chosen| (chosen.name.as_str(), &chosen.stats)));
        let config = PanelConfig {
            style: PanelStyle::Full,
            items: BTreeMap::from([(PanelStyle::Full, Metric::ALL.to_vec())]),
            fahrenheit: shared.saved.config.fahrenheit,
            ..Default::default()
        };
        let none = FrameStats::default();
        let stats = of.map_or(&none, |(_, stats)| stats);
        let view = view(&config, &shared.readings, stats, None, None);
        (of.map(|(name, _)| name.to_owned()), view)
    }

    /// A pessoa escolheu ver as temperaturas em °F.
    pub fn fahrenheit(&self) -> bool {
        self.lock().saved.config.fahrenheit
    }

    /// Os jogos da lista da pessoa.
    pub fn chosen_games(&self) -> Vec<(PathBuf, String)> {
        let shared = self.lock();
        let games = shared.saved.games.iter().filter(|game| !game.not_game);
        games
            .map(|game| (game.path.clone(), game.name.clone()))
            .collect()
    }

    pub fn window(&self) -> Option<Arc<AppWindow>> {
        let shared = self.lock();
        shared
            .chosen
            .as_ref()
            .map(|chosen| Arc::clone(&chosen.window))
    }

    /// Se o overlay aparece, em que canto e com que tamanho.
    pub fn floating_place(&self) -> (bool, Position, Option<Size>) {
        let shared = self.lock();
        let size = shared.chosen.as_ref().and_then(|chosen| chosen.size);
        (shared.saved.on, shared.saved.config.position, size)
    }

    pub fn set_floating_size(&self, size: Option<Size>) {
        if let Some(chosen) = &mut self.lock().chosen {
            chosen.size = size;
        }
    }

    pub fn set_room(&self, room: Size) {
        if let Some(chosen) = &mut self.lock().chosen {
            chosen.room = room;
        }
    }

    fn floating(&self) -> Option<Floating> {
        let shared = self.lock();
        let chosen = shared.chosen.as_ref()?;
        let config = shared.saved.config.clone();
        let since_reset = shared.reset_at.map(|at| at.elapsed());
        Some(Floating {
            view: view(
                &config,
                &shared.readings,
                &chosen.stats,
                since_reset.filter(|time| *time < RESET_NOTE),
                shared.notice().as_ref(),
            ),
            config,
            chart: chosen.stats.chart().collect(),
            room: chosen.room,
        })
    }

    /// Liga o overlay nesta janela, se ela não tiver anti-cheat.
    fn choose(&self, window: AppWindow, from_game: bool) {
        let path = window.path().to_owned();
        let (name, protected) = {
            let mut apps = self.apps.lock().unwrap();
            let name = apps.reader().map(|reader| reader.library.name(&path));
            let name = name.unwrap_or_else(|_| window.title());
            (name, apps.is_protected(&path))
        };
        let mut shared = self.lock();
        if protected {
            shared.refused = Some(Refused {
                name,
                path,
                at: Instant::now(),
            });
        } else {
            shared.refused = None;
            shared.put_on(window, name, from_game);
            if !from_game {
                shared.saved.on = true;
                shared.unsaved = true;
            }
            let _ = self.open.send(());
        }
        drop(shared);
        self.wake();
    }

    fn leave_window(&self) {
        let mut shared = self.lock();
        if let Some(chosen) = &shared.chosen
            && chosen.from_game
        {
            // Com o jogo ainda ligado, o overlay voltaria sozinho.
            let window = Arc::clone(&chosen.window);
            shared.saved.turn_off(window.path());
            shared.unsaved = true;
        }
        shared.rest();
        drop(shared);
        self.wake();
    }

    /// O atalho: põe o overlay na janela em foco ou, se ele já está nela, esconde e mostra. Tirar
    /// de vez, só no app: escondido, ele continua contando.
    fn choose_focused(&self, window: AppWindow) {
        let shared = self.lock();
        let same = |chosen: &Chosen| chosen.window.id() == window.id();
        let already = shared.chosen.as_ref().is_some_and(same);
        let in_game = shared.in_game == Some(window.pid());
        drop(shared);
        if already || in_game {
            self.change(|saved| saved.on = !saved.on);
        } else {
            self.choose(window, false);
        }
    }

    pub fn is_on(&self) -> bool {
        self.lock().saved.on
    }

    pub fn toggle(&self) {
        self.change(|saved| saved.on = !saved.on);
    }

    fn change(&self, change: impl FnOnce(&mut Saved)) {
        let mut shared = self.lock();
        change(&mut shared.saved);
        shared.unsaved = true;
        drop(shared);
        self.wake();
    }

    fn reset(&self) {
        let mut shared = self.lock();
        shared.reset = shared.reset.wrapping_add(1);
        shared.reset_at = Some(Instant::now());
        if let Some(chosen) = &mut shared.chosen {
            chosen.stats.reset();
        }
        drop(shared);
        self.wake();
    }

    fn info(&self) -> Info {
        let shared = self.lock();
        let config = shared.saved.config.clone();
        // Num jogo, os números do FPS só existem dentro dele: aqui ficam sem leitura.
        let none = FrameStats::default();
        let chosen = shared.chosen.as_ref();
        let stats = chosen.map_or(&none, |chosen| &chosen.stats);
        Info {
            on: shared.saved.on,
            view: view(&config, &shared.readings, stats, None, None),
            config,
            status: shared.status.clone(),
            reset_seconds: shared
                .reset_at
                .map(|at| at.elapsed())
                .filter(|time| *time < RESET_NOTE)
                .map(|time| time.as_secs()),
            hotkeys: ACTIONS
                .into_iter()
                .map(|action| HotkeyInfo {
                    action,
                    hotkey: find(&shared.saved.hotkeys, action),
                    state: find(&shared.hotkeys, action),
                })
                .collect(),
            hotkeys_in_game: shared.saved.hotkeys_in_game,
            window: chosen.map(|chosen| ChosenInfo {
                name: chosen.name.clone(),
                from_game: chosen.from_game,
                no_fps: match chosen.fps {
                    FpsState::NeedsPermission => Some(NoFps::NeedsPermission),
                    FpsState::Off | FpsState::Failed => Some(NoFps::Failed),
                    FpsState::Ready => {
                        (chosen.last_frame.elapsed() >= NO_FRAMES).then_some(NoFps::NoFrames)
                    }
                },
            }),
        }
    }

    fn save(&self) {
        let mut shared = self.lock();
        if !shared.unsaved {
            return;
        }
        shared.unsaved = false;
        let saved = shared.saved.clone();
        drop(shared);
        // Sem disco, a escolha vale até fechar e tenta gravar de novo na próxima mudança.
        let _ = save_settings(&self.file, &saved);
    }

    /// Registra os atalhos no Windows. Lista vazia solta as teclas.
    fn register(&self, bindings: Bindings) -> Result<BindingStates, String> {
        let hotkeys = self.hotkeys.lock().unwrap();
        let hotkeys = hotkeys.as_ref().ok_or("os atalhos não abriram")?;
        hotkeys.set(bindings).map_err(|e| e.to_string())
    }

    /// Pede todos os atalhos ao Windows. Fora de jogo, a thread do overlay solta os que sobram.
    fn use_hotkeys(&self, bindings: Bindings) -> Result<(), String> {
        let _changing = self.changing.lock().unwrap();
        self.lock().capturing = false;
        let states = self.register(bindings.clone())?;
        let mut shared = self.lock();
        shared.hotkeys = states;
        shared.all_hotkeys = Some(true);
        drop(shared);
        self.change(|saved| saved.hotkeys = bindings);
        Ok(())
    }

    /// Fica com todos os atalhos ou só com o da janela em foco, conforme haja um jogo aberto.
    fn refresh_hotkeys(&self) {
        let _changing = self.changing.lock().unwrap();
        let shared = self.lock();
        let all = !shared.saved.hotkeys_in_game || shared.in_use();
        if shared.capturing || shared.all_hotkeys == Some(all) {
            return;
        }
        let mut bindings = shared.saved.hotkeys.clone();
        drop(shared);
        bindings.retain(|(action, _)| all || *action == HotkeyAction::PickWindow);
        // Sem segurar `shared`: a thread dos atalhos pode estar esperando por ele.
        let Ok(states) = self.register(bindings) else {
            return;
        };
        let mut shared = self.lock();
        shared.all_hotkeys = Some(all);
        // Os que foram soltos continuam na tela como estavam.
        shared
            .hotkeys
            .retain(|(action, _)| find(&states, *action).is_none());
        shared.hotkeys.extend(states);
    }

    /// A biblioteca e a lista salva mudam juntas.
    fn choose_game(&self, path: PathBuf, name: String, is_game: bool) {
        self.apps.lock().unwrap().choose(&path, is_game);
        self.change(|saved| {
            let game = saved.game_mut(path, name);
            game.not_game = !is_game;
            if !is_game {
                game.on = false;
                game.record = false;
            }
        });
    }
}

/// Roda na thread dos atalhos, então volta rápido.
fn press(panel: &Arc<Panel>, action: HotkeyAction) {
    match action {
        HotkeyAction::TogglePanel => panel.toggle(),
        HotkeyAction::PanelStyle => {
            panel.change(|saved| saved.config.style = saved.config.style.next());
        }
        HotkeyAction::ResetStats => panel.reset(),
        HotkeyAction::PickWindow => {
            // A janela é a da hora em que a pessoa apertou. Procurar anti-cheat pode demorar.
            if let Some(window) = AppWindow::foreground() {
                let panel = Arc::clone(panel);
                std::thread::spawn(move || panel.choose_focused(window));
            }
        }
        HotkeyAction::ToggleRecording => {
            let _ = panel.orders.send(Order::Toggle);
        }
        HotkeyAction::Mark => {
            let _ = panel.orders.send(Order::Mark);
        }
        HotkeyAction::SaveNumbers => {
            let _ = panel.orders.send(Order::SaveNumbers);
        }
    }
}

fn find<T: Copy>(list: &[(HotkeyAction, T)], action: HotkeyAction) -> Option<T> {
    list.iter()
        .find(|(other, _)| *other == action)
        .map(|(_, value)| *value)
}

fn readings(snapshot: &Snapshot) -> Readings {
    let gpu = snapshot.gpus.first();
    let cpu = &snapshot.cpu;
    let memory = &snapshot.memory;
    Readings {
        cpu: PartReadings {
            temperature_c: cpu.temperature_c,
            temperature_max_c: cpu.temperature_max_c,
            usage_pct: cpu.usage_pct,
            clock_mhz: cpu.clock_mhz,
            power_w: cpu.power_w,
        },
        gpu: gpu.map_or_else(PartReadings::default, |gpu| PartReadings {
            temperature_c: gpu.temperature_c,
            temperature_max_c: gpu.temperature_max_c,
            usage_pct: gpu.usage_pct,
            clock_mhz: gpu.core_clock_mhz,
            power_w: gpu.power_w,
        }),
        vram: gpu.map_or_else(MemoryReadings::default, |gpu| MemoryReadings {
            used_bytes: gpu.vram_used_bytes.map(|bytes| bytes as f64),
            total_bytes: gpu.vram_total_bytes.map(|bytes| bytes as f64),
        }),
        memory: MemoryReadings {
            used_bytes: Some(memory.used_bytes as f64),
            total_bytes: Some(memory.total_bytes as f64),
        },
    }
}

/// Painel que está num jogo.
struct Attached {
    app: RunningApp,
    writer: PanelWriter,
    drew: bool,
    /// Tempo com o jogo na frente sem desenhar nada.
    waited: Duration,
    checked: Instant,
}

/// Jogo aberto em que o painel não entrou.
struct Tried {
    app: RunningApp,
    count: u32,
    next: Instant,
    /// Com um motivo, não tenta de novo enquanto este jogo estiver aberto.
    problem: Option<Situation>,
}

#[derive(Default)]
struct Worker {
    attached: Option<Attached>,
    tried: Vec<Tried>,
}

fn run(app: &AppHandle, panel: &Panel, dll: &Path, wakes: &Receiver<()>, closing: &AtomicBool) {
    let mut worker = Worker::default();
    let mut last = Instant::now();
    loop {
        let quiet = wakes.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout);
        // Arrastar um controle manda várias mudanças seguidas: basta a última.
        while wakes.try_recv().is_ok() {}
        if closing.load(Ordering::Relaxed) {
            break;
        }
        if quiet {
            panel.save();
        }
        worker.step(panel, dll, last.elapsed());
        last = Instant::now();
        panel.refresh_hotkeys();
        let _ = app.emit("panel", panel.info());
        if let Some(floating) = panel.floating() {
            let _ = app.emit("floating", floating);
        }
    }
    panel.save();
}

impl Worker {
    fn step(&mut self, panel: &Panel, dll: &Path, elapsed: Duration) {
        let mut shared = panel.lock();
        let saved = shared.saved.clone();
        let retry = std::mem::take(&mut shared.retry);
        let closed = |chosen: &mut Chosen| !chosen.window.is_open();
        shared.chosen.take_if(closed);
        shared.rested.take_if(closed);
        let turned_off = |chosen: &Chosen| chosen.from_game && !saved.is_on(chosen.window.path());
        if shared.chosen.as_ref().is_some_and(turned_off) {
            shared.rest();
        }
        shared
            .refused
            .take_if(|refused| refused.at.elapsed() >= REFUSED_NOTE);
        let has_window = shared.chosen.is_some();
        drop(shared);

        if retry {
            self.tried.clear();
        }
        self.tried
            .retain(|tried| !tried.app.has_exited() && saved.is_on(&tried.app.path));
        self.check(&saved, elapsed);
        if has_window {
            // Um overlay por vez.
            self.attached = None;
        } else if saved.on && self.attached.is_none() {
            self.enter(&saved, dll);
            if self.attached.is_none()
                && let Some(window) = self.window_above()
            {
                panel.choose(window, true);
            }
        }

        let mut shared = panel.lock();
        shared.in_game = self.attached.as_ref().map(|attached| attached.app.pid);
        shared.status = window_status(&shared).unwrap_or_else(|| self.status(&saved));
        if let Some(attached) = &self.attached {
            // O texto cabe sempre: o tamanho máximo tem teste em `pcmon-overlay`.
            let _ = attached.writer.set(&PanelState {
                config: shared.saved.config.clone(),
                readings: shared.readings.clone(),
                visible: shared.saved.on,
                reset: shared.reset,
                notice: shared.notice(),
            });
        }
    }

    /// Janela de um jogo ligado em que o overlay só pode ficar por cima.
    fn window_above(&self) -> Option<AppWindow> {
        let above = |tried: &Tried| tried.problem.is_some_and(Situation::works_above);
        let games: Vec<_> = self.tried.iter().filter(|tried| above(tried)).collect();
        if games.is_empty() {
            return None;
        }
        AppWindow::all()
            .into_iter()
            .find(|window| games.iter().any(|tried| tried.app.pid == window.pid()))
    }

    /// Tira o painel quando ele não pode ou não precisa mais ficar.
    fn check(&mut self, saved: &Saved, elapsed: Duration) {
        let Some(attached) = &mut self.attached else {
            return;
        };
        if attached.app.has_exited() || !saved.is_on(&attached.app.path) {
            self.attached = None;
            return;
        }
        let mut problem = None;
        if attached.checked.elapsed() >= CHECK_ANTI_CHEAT {
            attached.checked = Instant::now();
            // Sem conseguir conferir, também sai.
            problem = match anti_cheat_on_pc() {
                Ok(None) => None,
                Ok(Some(_)) => Some(Situation::PcProtected),
                Err(_) => Some(Situation::Failed),
            };
        }
        let drawing = attached.writer.is_drawing();
        if drawing {
            attached.drew = true;
        } else if attached.drew {
            // Saiu sozinho, como depois de o PC dormir. Entra de novo na próxima volta.
            if problem.is_none() {
                self.attached = None;
                return;
            }
        } else {
            let in_front = RunningApp::foreground().is_some_and(|app| app.pid == attached.app.pid);
            if in_front {
                attached.waited += elapsed.min(TICK * 2);
            }
            if attached.waited >= DRAWING_LIMIT {
                problem = problem.or(Some(Situation::NoGraphics));
            }
        }
        if problem.is_some()
            && let Some(attached) = self.attached.take()
        {
            self.tried.push(Tried {
                app: attached.app,
                count: 0,
                next: Instant::now(),
                problem,
            });
        }
    }

    fn enter(&mut self, saved: &Saved, dll: &Path) {
        if !saved.games.iter().any(|game| game.on) {
            return;
        }
        for app in RunningApp::with_window() {
            if !saved.is_on(&app.path) {
                continue;
            }
            let known = self.tried.iter().position(|tried| tried.app.pid == app.pid);
            if known.is_some_and(|index| {
                let tried = &self.tried[index];
                tried.problem.is_some() || tried.next > Instant::now()
            }) {
                continue;
            }
            match attach(app.pid, dll) {
                Ok(writer) => {
                    if let Some(index) = known {
                        self.tried.remove(index);
                    }
                    self.attached = Some(Attached {
                        app,
                        writer,
                        drew: false,
                        waited: Duration::ZERO,
                        checked: Instant::now(),
                    });
                    return;
                }
                Err(error) => {
                    let index = known.unwrap_or_else(|| {
                        self.tried.push(Tried {
                            app,
                            count: 0,
                            next: Instant::now(),
                            problem: None,
                        });
                        self.tried.len() - 1
                    });
                    let tried = &mut self.tried[index];
                    tried.count += 1;
                    tried.next = Instant::now() + RETRY;
                    tried.problem = final_problem(&error, tried.count);
                }
            }
        }
    }

    fn status(&self, saved: &Saved) -> Status {
        let named = |situation, app: &RunningApp| Status {
            situation,
            game: saved.game(&app.path).map(|game| game.name.clone()),
            path: Some(app.path.clone()),
        };
        let plain = |situation| Status {
            situation,
            game: None,
            path: None,
        };
        if !saved.on {
            return match &self.attached {
                // Escondido, ele continua contando no jogo.
                Some(attached) => named(Situation::Off, &attached.app),
                None => plain(Situation::Off),
            };
        }
        if let Some(attached) = &self.attached {
            let situation = if attached.drew {
                Situation::Showing
            } else {
                Situation::Opening
            };
            return named(situation, &attached.app);
        }
        if let Some(tried) = self.tried.last() {
            return named(tried.problem.unwrap_or(Situation::Opening), &tried.app);
        }
        plain(if saved.games.iter().any(|game| game.on) {
            Situation::Waiting
        } else {
            Situation::NoGames
        })
    }
}

/// A janela escolhida, ou a que foi recusada agora, vem antes dos jogos.
fn window_status(shared: &Shared) -> Option<Status> {
    let named = |situation, name: &str, path: &Path| Status {
        situation,
        game: Some(name.to_owned()),
        path: Some(path.to_owned()),
    };
    if let Some(refused) = &shared.refused {
        return Some(named(Situation::Protected, &refused.name, &refused.path));
    }
    let chosen = shared.chosen.as_ref()?;
    let situation = if shared.saved.on {
        Situation::Showing
    } else {
        Situation::Off
    };
    Some(named(situation, &chosen.name, chosen.window.path()))
}

/// `None` enquanto ainda vale tentar.
fn final_problem(error: &anyhow::Error, count: u32) -> Option<Situation> {
    if let Some(protected) = error.downcast_ref::<Protected>() {
        return Some(if protected.in_game {
            Situation::Protected
        } else {
            Situation::PcProtected
        });
    }
    match error.downcast_ref::<Unsupported>() {
        Some(Unsupported::Bits32) => Some(Situation::Bits32),
        Some(Unsupported::OnlyAbove) => Some(Situation::OnlyAbove),
        Some(Unsupported::NoGraphics) => (count >= TRIES_GRAPHICS).then_some(Situation::NoGraphics),
        None => (count >= TRIES).then_some(Situation::Failed),
    }
}

type Shown<'a> = State<'a, Arc<Panel>>;

#[tauri::command]
pub fn panel_info(panel: Shown<'_>) -> Info {
    panel.info()
}

#[tauri::command]
pub fn set_panel_on(panel: Shown<'_>, on: bool) {
    panel.change(|saved| saved.on = on);
}

#[tauri::command]
pub fn set_panel(panel: Shown<'_>, config: PanelConfig) {
    panel.change(|saved| {
        let fahrenheit = saved.config.fahrenheit;
        saved.config = PanelConfig {
            fahrenheit,
            ..config.normalized()
        };
    });
}

#[tauri::command]
pub fn reset_panel_config(panel: Shown<'_>) {
    panel.change(|saved| {
        saved.config = PanelConfig {
            fahrenheit: saved.config.fahrenheit,
            style: saved.config.style,
            items: saved.config.items.clone(),
            ..Default::default()
        };
    });
}

/// A unidade é a mesma do resto do app.
#[tauri::command]
pub fn set_panel_fahrenheit(panel: Shown<'_>, fahrenheit: bool) {
    if panel.lock().saved.config.fahrenheit != fahrenheit {
        panel.change(|saved| saved.config.fahrenheit = fahrenheit);
    }
}

#[tauri::command]
pub fn reset_panel_stats(panel: Shown<'_>) {
    panel.reset();
}

#[tauri::command]
pub fn retry_panel(panel: Shown<'_>) {
    panel.lock().retry = true;
    panel.wake();
}

/// Ligar um jogo também liga o overlay: é o que a pessoa acabou de pedir.
#[tauri::command(async)]
pub fn set_panel_game(panel: Shown<'_>, path: PathBuf, name: String, on: bool) {
    if on {
        panel.choose_game(path.clone(), name.clone(), true);
    }
    panel.change(|saved| {
        saved.on |= on;
        saved.game_mut(path, name).on = on;
    });
}

/// Os programas abertos, com o que cada um gasta. O próprio Coolhead fica de fora.
#[tauri::command]
pub async fn open_programs(panel: Shown<'_>, hidden: bool) -> Result<Vec<Program>, String> {
    let panel = Arc::clone(&panel);
    tauri::async_runtime::spawn_blocking(move || programs(&panel, hidden))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn programs(panel: &Panel, hidden: bool) -> anyhow::Result<Vec<Program>> {
    let own = std::env::current_exe()?;
    let apps = panel.apps.lock().unwrap().reader()?.sample(hidden)?;
    let shared = panel.lock();
    let own = |app: &AppSample| app.path.as_ref().is_some_and(|p| same_program(p, &own));
    Ok(apps
        .into_iter()
        .filter(|app| !own(app))
        .map(|app| Program {
            refused: app.path.as_ref().is_some_and(|p| shared.saved.refuses(p)),
            app,
        })
        .collect())
}

#[tauri::command(async)]
pub fn my_games(panel: Shown<'_>) -> Vec<MyGame> {
    let games = panel.lock().saved.games.clone();
    let games = games.into_iter().map(|game| MyGame {
        key: game.path.to_string_lossy().to_lowercase(),
        exists: game.path.is_file(),
        path: game.path,
        name: game.name,
        game: !game.not_game,
    });
    games.collect()
}

#[tauri::command(async)]
pub fn game_options(panel: Shown<'_>, path: PathBuf) -> GameOptionsInfo {
    let known = panel.lock().saved.game(&path).cloned();
    let game = known.unwrap_or_else(|| SavedGame::new(path.clone(), String::new()));
    GameOptionsInfo {
        options: GameOptions {
            on: game.on,
            record: game.record,
            limit_s: game.limit_s,
            warn_hot: game.warn_hot,
        },
        protected: panel.apps.lock().unwrap().is_protected(&path),
    }
}

/// Ligar o overlay num jogo também liga o overlay.
#[tauri::command(async)]
pub fn set_game_options(panel: Shown<'_>, path: PathBuf, name: String, options: GameOptions) {
    panel.choose_game(path.clone(), name.clone(), true);
    panel.change(|saved| {
        let game = saved.game_mut(path, name);
        let turned_on = options.on && !game.on;
        game.on = options.on;
        game.record = options.record;
        game.limit_s = options.limit_s.map(|limit| limit.clamp(1, LONGEST_S));
        game.warn_hot = options.warn_hot;
        saved.on |= turned_on;
    });
}

/// "É um jogo" ou "Não é um jogo". As gravações ficam como estão.
#[tauri::command(async)]
pub fn set_is_game(panel: Shown<'_>, path: PathBuf, name: String, is_game: bool) {
    panel.choose_game(path, name, is_game);
}

/// A pessoa escolhe o arquivo do jogo. `None` se ela desistir.
#[tauri::command]
pub async fn add_game(app: AppHandle, panel: Shown<'_>) -> Result<Option<MyGame>, String> {
    let panel = Arc::clone(&panel);
    let owner = app
        .get_webview_window("main")
        .and_then(|window| window.hwnd().ok())
        .map(|window| window.0 as isize);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = exe_picker::pick(owner)? else {
            return Ok(None);
        };
        let is_exe = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
        anyhow::ensure!(is_exe && path.is_file(), "escolha um arquivo .exe");
        anyhow::ensure!(
            !same_program(&path, &std::env::current_exe()?),
            "este é o próprio Coolhead"
        );
        let name = panel.apps.lock().unwrap().reader()?.library.name(&path);
        panel.choose_game(path.clone(), name.clone(), true);
        Ok(Some(MyGame {
            key: path.to_string_lossy().to_lowercase(),
            path,
            name,
            game: true,
            exists: true,
        }))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: anyhow::Error| e.to_string())
}

/// Fora de jogo, solta as teclas para os outros programas.
#[tauri::command]
pub fn set_hotkeys_only_in_game(panel: Shown<'_>, on: bool) {
    panel.change(|saved| saved.hotkeys_in_game = on);
}

/// Jogos já escolhidos e programas abertos agora.
#[tauri::command]
pub async fn panel_games(panel: Shown<'_>) -> Result<Vec<GameInfo>, String> {
    let panel = Arc::clone(&panel);
    tauri::async_runtime::spawn_blocking(move || games(&panel))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn games(panel: &Panel) -> anyhow::Result<Vec<GameInfo>> {
    let saved = panel.lock().saved.clone();
    let mut apps = panel.apps.lock().unwrap();
    let own = std::env::current_exe()?;
    let mut games: Vec<GameInfo> = saved
        .games
        .into_iter()
        .map(|game| GameInfo {
            path: game.path,
            name: game.name,
            on: game.on,
            protected: false,
            game: !game.not_game,
        })
        .collect();
    for app in apps.reader()?.sample(false)? {
        let Some(path) = app.path else { continue };
        if same_program(&path, &own) || games.iter().any(|game| same_program(&game.path, &path)) {
            continue;
        }
        games.push(GameInfo {
            path,
            name: app.name,
            on: false,
            protected: false,
            game: app.kind != AppKind::App,
        });
    }
    for game in &mut games {
        game.protected = apps.is_protected(&game.path);
    }
    Ok(games)
}

/// Janelas em que o overlay pode aparecer, com a que está na frente primeiro.
#[tauri::command]
pub async fn open_windows(panel: Shown<'_>) -> Result<Vec<WindowInfo>, String> {
    let panel = Arc::clone(&panel);
    tauri::async_runtime::spawn_blocking(move || windows(&panel))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn windows(panel: &Panel) -> anyhow::Result<Vec<WindowInfo>> {
    let chosen = panel.window().map(|window| window.id());
    let mut apps = panel.apps.lock().unwrap();
    AppWindow::all()
        .into_iter()
        .map(|window| {
            let library = &mut apps.reader()?.library;
            Ok(WindowInfo {
                id: window.id(),
                name: library.name(window.path()),
                title: window.title(),
                game: library.kind(window.path()) != AppKind::App,
                protected: apps.is_protected(window.path()),
                chosen: chosen == Some(window.id()),
            })
        })
        .collect()
}

/// `None` tira o overlay da janela. Devolve `false` se ela já fechou.
#[tauri::command]
pub async fn pick_window(panel: Shown<'_>, id: Option<isize>) -> Result<bool, String> {
    let panel = Arc::clone(&panel);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(id) = id else {
            panel.leave_window();
            return true;
        };
        let window = AppWindow::find(id);
        let found = window.is_some();
        if let Some(window) = window {
            panel.choose(window, false);
        }
        found
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn floating(panel: Shown<'_>) -> Option<Floating> {
    panel.floating()
}

#[tauri::command]
pub fn set_floating_size(panel: Shown<'_>, width: f64, height: f64) {
    panel.set_floating_size(Some(Size { width, height }));
}

/// Solta as teclas enquanto a pessoa escolhe outras; `false` volta ao que estava.
#[tauri::command]
pub fn capture_hotkeys(panel: Shown<'_>, on: bool) -> Result<(), String> {
    if !on {
        let bindings = panel.lock().saved.hotkeys.clone();
        return panel.use_hotkeys(bindings);
    }
    let _changing = panel.changing.lock().unwrap();
    panel.lock().capturing = true;
    panel.register(Vec::new()).map(|_| ())
}

/// Só guarda se o Windows aceitar. `replace` tira a tecla da outra ação do Coolhead.
#[tauri::command]
pub fn set_hotkey(
    panel: Shown<'_>,
    action: HotkeyAction,
    hotkey: Hotkey,
    replace: bool,
) -> Result<HotkeyState, String> {
    let _changing = panel.changing.lock().unwrap();
    let old = panel.lock().saved.hotkeys.clone();
    let mut bindings = old.clone();
    bindings.retain(|(other, keys)| *other != action && !(replace && *keys == hotkey));
    // No fim da lista, a tecla repetida é acusada nesta ação, não na que já existia.
    bindings.push((action, hotkey));
    let states = panel.register(bindings.clone())?;
    let state = find(&states, action).ok_or("o atalho sumiu")?;
    let (states, bindings) = if state == HotkeyState::Active {
        (states, bindings)
    } else {
        (panel.register(old.clone())?, old)
    };
    let mut shared = panel.lock();
    shared.hotkeys = states;
    shared.all_hotkeys = Some(true);
    shared.capturing = false;
    drop(shared);
    panel.change(|saved| saved.hotkeys = bindings);
    Ok(state)
}

#[tauri::command]
pub fn reset_hotkeys(panel: Shown<'_>) -> Result<(), String> {
    panel.use_hotkeys(first_hotkeys())
}

/// Nomes das teclas que mudam com o teclado, como o Ç, pelo código no Windows.
#[tauri::command]
pub fn key_names() -> HashMap<u16, String> {
    layout_key_names()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Panel {
        let (wake, open, orders) = (channel().0, channel().0, channel().0);
        Panel::new(PathBuf::from(r"X:\nada\overlay.json"), wake, open, orders)
    }

    #[test]
    fn a_refused_game_leaves_the_list_and_can_come_back() {
        let panel = panel();
        let path = Path::new(r"C:\Jogos\Um\Jogo.exe");
        panel.remember(path, "Jogo");
        panel.change(|saved| {
            let game = saved.game_mut(path.to_owned(), String::new());
            (game.on, game.record, game.limit_s) = (true, true, Some(180));
        });
        assert_eq!(panel.lock().saved.games.len(), 1);
        assert!(panel.records(path) && panel.limit_s(path) == Some(180));

        let same = PathBuf::from(r"c:\jogos\um\JOGO.exe");
        panel.choose_game(same.clone(), "Outro nome".into(), false);
        assert_eq!(panel.game_name(path), None);
        assert!(panel.refuses(path) && panel.chosen_games().is_empty());
        assert!(!panel.records(path) && !panel.lock().saved.is_on(path));
        // Reconhecer de novo não desfaz a escolha da pessoa.
        panel.remember(path, "Jogo");
        assert!(panel.refuses(path));

        panel.choose_game(same, "Outro nome".into(), true);
        assert_eq!(panel.game_name(path).as_deref(), Some("Jogo"));
        assert_eq!(panel.limit_s(path), Some(180));
        let apps = panel.apps.lock().unwrap();
        assert!(apps.choices.last().unwrap().1);
    }

    #[test]
    fn games_saved_before_the_options_still_open() {
        let old = r#"{"path":"C:\\Jogo.exe","name":"Jogo","on":true}"#;
        let game: SavedGame = serde_json::from_str(old).unwrap();
        assert!(game.on && game.warn_hot && !game.not_game && !game.record);
        assert_eq!(game.limit_s, None);
    }

    #[test]
    fn a_hot_part_warns_once_until_it_cools() {
        let panel = panel();
        let path = PathBuf::from(r"C:\Jogo.exe");
        panel.remember(&path, "Jogo");
        let mut shared = panel.lock();
        shared.status.path = Some(path);
        let gpu = |celsius| Readings {
            gpu: PartReadings {
                temperature_c: Some(celsius),
                temperature_max_c: Some(87.0),
                ..Default::default()
            },
            ..Default::default()
        };
        let text = |shared: &Shared| shared.notice().map(|notice| notice.text);
        shared.read(gpu(80.0));
        assert_eq!(text(&shared), None);
        shared.read(gpu(87.0));
        assert_eq!(text(&shared).as_deref(), Some("Placa de vídeo a 87°"));
        shared.saved.config.fahrenheit = true;
        assert_eq!(text(&shared).as_deref(), Some("Placa de vídeo a 189°F"));

        // Oscilar perto do limite não repete o aviso.
        shared.hot[1] = Instant::now().checked_sub(HOT_NOTE);
        for celsius in [86.0, 85.0, 87.0] {
            shared.read(gpu(celsius));
        }
        assert_eq!(text(&shared), None);
        shared.read(gpu(84.0));
        shared.read(gpu(88.0));
        assert!(text(&shared).is_some());
        shared.saved.games[0].warn_hot = false;
        assert_eq!(text(&shared), None);
    }

    fn average(panel: &Panel) -> Option<f64> {
        let shared = panel.lock();
        shared
            .chosen
            .as_ref()
            .and_then(|chosen| chosen.stats.average())
    }

    #[test]
    fn hiding_keeps_counting_and_reset_keeps_the_choices() {
        let mut windows = AppWindow::all().into_iter();
        // Sem nenhuma janela aberta no PC, não há o que conferir.
        let Some(window) = windows.next() else { return };
        let id = window.id();
        let again = || AppWindow::find(id).unwrap();
        let (wake, _wakes) = channel();
        let (open, _opens) = channel();
        let (orders, _) = channel();
        let panel = Panel::new(PathBuf::from(r"X:\nada\overlay.json"), wake, open, orders);
        let count = |ms| panel.add_frames(FpsState::Ready, |_, _| vec![(ms, ms)]);
        panel.change(|saved| {
            saved.config.style = PanelStyle::Full;
            saved.config.opacity_pct = 85;
        });
        panel.lock().put_on(window, "Jogo".into(), false);
        count(10.0);
        let config = panel.lock().saved.config.clone();

        // Duas vezes na mesma janela: esconde e mostra, e os quadros do meio contam.
        panel.lock().saved.on = true;
        panel.choose_focused(again());
        assert!(!panel.lock().saved.on);
        count(30.0);
        panel.choose_focused(again());
        assert!(panel.lock().saved.on);
        assert_eq!(average(&panel), Some(50.0));

        // Tirar e pôr de novo na mesma janela também continua de onde estava.
        panel.leave_window();
        assert_eq!(average(&panel), None);
        panel.lock().put_on(again(), "Jogo".into(), false);
        assert_eq!(average(&panel), Some(50.0));

        panel.reset();
        assert_eq!(average(&panel), None);
        assert_eq!(panel.lock().saved.config, config);
    }

    #[test]
    fn starts_off_with_only_the_working_hotkeys() {
        let saved = Saved::read(Path::new(r"X:\nada\overlay.json"));
        assert!(!saved.on && saved.games.is_empty());
        assert_eq!(saved.hotkeys.len(), ACTIONS.len());
    }

    #[test]
    fn older_choices_gain_the_new_hotkey_only_if_it_is_free() {
        let folder = std::env::temp_dir().join(format!("coolhead-teclas-{}", std::process::id()));
        let file = folder.join("overlay.json");
        let mut saved = Saved::default();
        let pick = find(&saved.hotkeys, HotkeyAction::PickWindow).unwrap();
        saved
            .hotkeys
            .retain(|(action, _)| *action != HotkeyAction::PickWindow);
        save_settings(&file, &saved).unwrap();
        let hotkeys = Saved::read(&file).hotkeys;
        assert_eq!(find(&hotkeys, HotkeyAction::PickWindow), Some(pick));

        saved.hotkeys[0].1 = pick;
        save_settings(&file, &saved).unwrap();
        let hotkeys = Saved::read(&file).hotkeys;
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(find(&hotkeys, HotkeyAction::PickWindow), None);
    }

    #[test]
    fn the_new_compact_arrives_once_and_only_for_who_never_changed_it() {
        let folder = std::env::temp_dir().join(format!("coolhead-compacto-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("overlay.json");
        let compact = |saved: &Saved| saved.config.items[&PanelStyle::Compact].clone();
        let old = |items: &str| {
            let text = format!(r#"{{"on":true,"config":{{"items":{{"compact":[{items}]}}}}}}"#);
            std::fs::write(&file, text).unwrap();
            Saved::read(&file)
        };
        let base = r#""fps","average","low_1","low_01","cpu_temperature","gpu_temperature""#;
        let untouched = PanelConfig::default().items[&PanelStyle::Line].clone();
        let mut renewed = old(base);
        assert!(renewed.on);
        assert_eq!(
            compact(&renewed),
            PanelConfig::default().items[&PanelStyle::Compact]
        );

        // O que a pessoa desliga depois da troca não volta, nem se sobrar a lista antiga.
        renewed
            .config
            .items
            .insert(PanelStyle::Compact, untouched.clone());
        save_settings(&file, &renewed).unwrap();
        assert_eq!(compact(&Saved::read(&file)), untouched);

        let chosen = old(r#""fps","gpu_temperature""#);
        assert_eq!(compact(&chosen), [Metric::Fps, Metric::GpuTemperature]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn choices_survive_closing_the_app() {
        let folder = std::env::temp_dir().join(format!("coolhead-painel-{}", std::process::id()));
        let file = folder.join("overlay.json");
        let mut saved = Saved {
            on: true,
            ..Default::default()
        };
        saved.config.opacity_pct = 90;
        let game = SavedGame::new(r"C:\Jogos\Um\Jogo.exe".into(), "Jogo".into());
        saved.games.push(SavedGame { on: true, ..game });
        save_settings(&file, &saved).unwrap();
        let read = Saved::read(&file);
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(read.config, saved.config);
        assert_eq!(read.hotkeys, saved.hotkeys);
        assert!(read.on && read.is_on(Path::new(r"c:\jogos\um\jogo.exe")));
        assert!(!read.is_on(Path::new(r"C:\Jogos\Outro\Jogo.exe")));

        let mut off = read;
        off.turn_off(Path::new(r"C:\Jogos\Outro\Jogo.exe"));
        assert!(off.is_on(Path::new(r"C:\Jogos\Um\Jogo.exe")));
        off.turn_off(Path::new(r"c:\jogos\um\jogo.exe"));
        assert!(!off.is_on(Path::new(r"C:\Jogos\Um\Jogo.exe")));
    }

    #[test]
    fn only_final_reasons_stop_the_retries() {
        let protected = |in_game| {
            Protected {
                found: "x".into(),
                in_game,
            }
            .into()
        };
        assert_eq!(
            final_problem(&protected(true), 1),
            Some(Situation::Protected)
        );
        assert_eq!(
            final_problem(&protected(false), 1),
            Some(Situation::PcProtected)
        );
        let graphics = Unsupported::NoGraphics.into();
        assert_eq!(final_problem(&graphics, 1), None);
        assert_eq!(
            final_problem(&graphics, TRIES_GRAPHICS),
            Some(Situation::NoGraphics)
        );
        let rules = Unsupported::OnlyAbove.into();
        assert_eq!(final_problem(&rules, 1), Some(Situation::OnlyAbove));
        assert!(Situation::OnlyAbove.works_above() && Situation::NoGraphics.works_above());
        assert!(!Situation::Protected.works_above() && !Situation::PcProtected.works_above());
        let other = anyhow::anyhow!("x");
        assert_eq!(final_problem(&other, 1), None);
        assert_eq!(final_problem(&other, TRIES), Some(Situation::Failed));
    }
}
