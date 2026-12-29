//! Modo Jogo: liga quando um jogo escolhido abre e desfaz tudo quando ele fecha.
//!
//! O valor de antes vai para o disco antes de cada mudança. Se o app ou o PC cair, a próxima
//! abertura desfaz.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use pcmon_core::{
    AppKind, AppsReader, PowerPlan, RunningApp, ask_to_close, has_window, key, load_settings,
    on_mains, reopen, same_program, save_settings,
};
use pcmon_overlay::{anti_cheat_in_game, is_anti_cheat};
use pcmon_tweaks::off_limits::OffLimits;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::panel::Panel;
use crate::sessions::{Sessions, now_ms};

pub const FILE: &str = "modo-jogo.json";
const BEAT: Duration = Duration::from_secs(1);
/// Painéis de driver, e os apps da Loja, que não abrem de novo pelo caminho do arquivo.
const LEFT_ALONE: [&str; 6] = [
    r"\nvidia corporation\",
    r"\program files\nvidia\",
    r"\program files\amd\",
    r"\program files\intel\",
    r"\program files\realtek\",
    r"\windowsapps\",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Program {
    path: PathBuf,
    name: String,
    close: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Named {
    pub path: PathBuf,
    pub name: String,
}

/// Como ficou cada parte, para a tela.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Step {
    #[default]
    Off,
    On,
    /// Já estava assim antes do Coolhead.
    Already,
    /// O jogo não deixou mudar. Não tenta de novo.
    Refused,
    /// Este PC não tem o plano de alto desempenho.
    Missing,
    OnBattery,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Stop {
    /// O pedido foi feito. Se o app cair aqui, o programa pode ter fechado.
    Asked,
    Closed,
    /// Tem algo sem salvar, ou só saiu da tela.
    Stayed,
    /// Não estava aberto: não há o que reabrir.
    NotOpen,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stopped {
    path: PathBuf,
    name: String,
    memory_bytes: Option<u64>,
    state: Stop,
}

/// O que ficou diferente de verdade: o que já estava assim não conta.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Did {
    priority: bool,
    power: bool,
    closed: Vec<String>,
}

impl Did {
    /// Um programa fechado no primeiro teste pode já não estar aberto no segundo.
    pub fn join(&mut self, more: Did) {
        self.priority |= more.priority;
        self.power |= more.power;
        for name in more.closed {
            if !self.closed.contains(&name) {
                self.closed.push(name);
            }
        }
    }
}

/// O que está mudado agora, com o valor de antes.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Active {
    game: Named,
    pid: u32,
    since_ms: u64,
    priority: Step,
    priority_before: Option<u32>,
    power: Step,
    plan_before: Option<String>,
    programs: Vec<Stopped>,
    /// Terminou de ligar.
    ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: bool,
    priority: bool,
    power: bool,
    programs: Vec<Program>,
    /// Os jogos em que ele liga.
    games: Vec<Named>,
    active: Option<Active>,
    /// Um plano de energia que não voltou. Tenta de novo na próxima abertura.
    plan_left: Option<String>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            on: false,
            priority: true,
            power: true,
            programs: Vec::new(),
            games: Vec::new(),
            active: None,
            plan_left: None,
        }
    }
}

/// Um jogo aberto, do jeito que a tela Jogos viu.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenGame {
    pub pid: u32,
    pub game: Named,
}

struct Shared {
    saved: Saved,
    open: Vec<OpenGame>,
    /// "Desfazer agora": vale até este jogo fechar.
    dismissed: Option<u32>,
    /// O teste de antes e depois manda neste jogo.
    test: Option<(PathBuf, bool)>,
    /// Ligando ou desfazendo.
    working: bool,
    closing: bool,
    recovered: bool,
    problem: Option<String>,
}

impl Shared {
    /// O jogo em que o Modo Jogo deve estar ligado agora.
    fn wanted(&self) -> Option<OpenGame> {
        if self.closing {
            return None;
        }
        let wants = |open: &&OpenGame| {
            if self.dismissed == Some(open.pid) {
                return false;
            }
            match &self.test {
                Some((path, on)) if same_program(path, &open.game.path) => *on,
                _ => {
                    self.saved.on
                        && self
                            .saved
                            .games
                            .iter()
                            .any(|game| same_program(&game.path, &open.game.path))
                }
            }
        };
        // Com dois jogos abertos, o que já está ligado continua.
        let current = self.saved.active.as_ref().map(|active| active.pid);
        let mut list = self.open.iter().filter(wants);
        list.clone()
            .find(|open| Some(open.pid) == current)
            .or_else(|| list.next())
            .cloned()
    }
}

pub struct GameMode {
    file: PathBuf,
    shared: Mutex<Shared>,
    wake: Condvar,
    reader: Mutex<Option<AppsReader>>,
    panel: Arc<Panel>,
}

/// Desfaz primeiro o que ficou da última vez.
pub fn open(folder: &Path, panel: Arc<Panel>) -> (Arc<GameMode>, JoinHandle<()>) {
    let mode = Arc::new(GameMode::read(folder.join(FILE), panel));
    let worker = Arc::clone(&mode);
    (mode, std::thread::spawn(move || worker.run()))
}

impl GameMode {
    fn read(file: PathBuf, panel: Arc<Panel>) -> Self {
        Self {
            shared: Mutex::new(Shared {
                saved: load_settings(&file).unwrap_or_default(),
                open: Vec::new(),
                dismissed: None,
                test: None,
                working: true,
                closing: false,
                recovered: false,
                problem: None,
            }),
            file,
            wake: Condvar::new(),
            reader: Mutex::default(),
            panel,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn save(&self, shared: &Shared) -> anyhow::Result<()> {
        save_settings(&self.file, &shared.saved)
    }

    /// Muda uma escolha da pessoa e avisa quem liga e desliga.
    fn change(&self, change: impl FnOnce(&mut Shared)) -> anyhow::Result<()> {
        let mut shared = self.lock();
        change(&mut shared);
        self.wake.notify_all();
        self.save(&shared)
    }

    /// Muda o registro do que está ligado. Volta erro se não foi para o disco.
    fn note(&self, change: impl FnOnce(&mut Active)) -> anyhow::Result<()> {
        let mut shared = self.lock();
        if let Some(active) = &mut shared.saved.active {
            change(active);
        }
        self.save(&shared)
    }

    pub fn set_open(&self, open: Vec<OpenGame>) {
        let mut shared = self.lock();
        if shared.open == open {
            return;
        }
        if !open.iter().any(|game| Some(game.pid) == shared.dismissed) {
            shared.dismissed = None;
        }
        shared.open = open;
        self.wake.notify_all();
    }

    pub fn open_games(&self) -> Vec<Named> {
        let shared = self.lock();
        shared.open.iter().map(|open| open.game.clone()).collect()
    }

    pub fn set_test(&self, test: Option<(PathBuf, bool)>) {
        self.lock().test = test;
        self.wake.notify_all();
    }

    /// Se está ligado neste jogo. `None` enquanto muda.
    pub fn is_on(&self, path: &Path) -> Option<bool> {
        let shared = self.lock();
        let active = shared.saved.active.as_ref();
        if shared.working || active.map(|active| active.pid) != shared.wanted().map(|g| g.pid) {
            return None;
        }
        Some(active.is_some_and(|active| same_program(&active.game.path, path)))
    }

    /// O que ele mudou no jogo aberto, para o recibo do teste.
    pub fn did(&self) -> Option<Did> {
        let shared = self.lock();
        let active = shared.saved.active.as_ref()?;
        let closed = active.programs.iter().filter(|p| p.state == Stop::Closed);
        Some(Did {
            priority: active.priority == Step::On,
            power: active.power == Step::On,
            closed: closed.map(|program| program.name.clone()).collect(),
        })
    }

    /// Ao fechar o app: quem chama espera a thread, que desfaz antes de sair.
    pub fn close(&self) {
        self.lock().closing = true;
        self.wake.notify_all();
    }

    fn run(&self) {
        self.recover();
        loop {
            let mut shared = self.lock();
            shared.working = false;
            if shared.closing && shared.saved.active.is_none() {
                return;
            }
            let (active, wanted) = (shared.saved.active.clone(), shared.wanted());
            let gone = active
                .as_ref()
                .is_some_and(|a| RunningApp::again(a.pid, &a.game.path).is_none());
            let same = active.as_ref().map(|a| a.pid) == wanted.as_ref().map(|w| w.pid);
            if same && !gone {
                if active.is_some_and(|active| power_is_stale(&active)) {
                    drop(shared);
                    self.follow_mains();
                    continue;
                }
                let waited = self.wake.wait_timeout(shared, BEAT);
                drop(waited);
                continue;
            }
            shared.working = true;
            if let Some(active) = active {
                if gone {
                    shared.open.retain(|open| open.pid != active.pid);
                }
                drop(shared);
                self.undo();
            } else if let Some(game) = wanted {
                drop(shared);
                self.apply(game);
            }
        }
    }

    fn recover(&self) {
        let shared = self.lock();
        let (left, plan) = (
            shared.saved.active.is_some(),
            shared.saved.plan_left.clone(),
        );
        drop(shared);
        if left {
            self.undo();
            self.lock().recovered = true;
        } else if let Some(plan) = plan
            && restore_plan(&plan).is_ok()
        {
            let mut shared = self.lock();
            shared.saved.plan_left = None;
            let _ = self.save(&shared);
        }
    }

    fn apply(&self, OpenGame { pid, game }: OpenGame) {
        let Some(app) = RunningApp::again(pid, &game.path) else {
            self.lock().open.retain(|open| open.pid != pid);
            return;
        };
        let mut shared = self.lock();
        shared.problem = None;
        shared.recovered = false;
        shared.saved.active = Some(Active {
            game: game.clone(),
            pid,
            since_ms: now_ms(),
            priority: Step::Off,
            priority_before: None,
            power: Step::Off,
            plan_before: None,
            programs: Vec::new(),
            ready: false,
        });
        let (priority, programs) = (shared.saved.priority, shared.saved.programs.clone());
        if let Err(error) = self.save(&shared) {
            // Sem o registro, não daria para desfazer depois de uma queda.
            shared.saved.active = None;
            shared.dismissed = Some(pid);
            shared.problem = Some(format!("Não ligou: {error:#}"));
            return;
        }
        drop(shared);
        if priority {
            let raised = app
                .raise_priority(|before| self.note(|active| active.priority_before = Some(before)));
            let step = match raised {
                Ok(true) => Step::On,
                Ok(false) => Step::Already,
                Err(_) => Step::Refused,
            };
            let _ = self.note(|active| active.priority = step);
        }
        self.follow_mains();
        self.close_programs(&programs, &game.path);
        let _ = self.note(|active| active.ready = true);
        let stayed = self.lock().saved.active.as_ref().and_then(|active| {
            let mut stayed = active.programs.iter().filter(|p| p.state == Stop::Stayed);
            stayed.next().map(|program| program.name.clone())
        });
        self.panel.flash(match stayed {
            Some(name) => format!("Modo Jogo ligado. {name} continua aberto"),
            None => "Modo Jogo ligado".into(),
        });
    }

    /// O plano de alto desempenho só vale na tomada.
    fn follow_mains(&self) {
        let shared = self.lock();
        let (wants, Some(active)) = (shared.saved.power, shared.saved.active.clone()) else {
            return;
        };
        drop(shared);
        let mut before = active.plan_before;
        let step = if !wants || !on_mains() {
            if let Some(plan) = before.take()
                && restore_plan(&plan).is_err()
            {
                before = Some(plan);
            }
            if wants { Step::OnBattery } else { Step::Off }
        } else if before.is_some() {
            Step::On
        } else {
            match PowerPlan::active() {
                Ok(plan) if plan == PowerPlan::HIGH => Step::Already,
                Ok(_) if !PowerPlan::HIGH.exists() => Step::Missing,
                Ok(plan) => {
                    let text = plan.to_string();
                    before = Some(text.clone());
                    self.note(|active| active.plan_before = Some(text))
                        .and_then(|()| PowerPlan::HIGH.activate())
                        .map_or(Step::Failed, |()| Step::On)
                }
                Err(_) => Step::Failed,
            }
        };
        let _ = self.note(|active| {
            active.plan_before = before;
            active.power = step;
        });
    }

    fn close_programs(&self, programs: &[Program], game: &Path) {
        let chosen: Vec<_> = programs.iter().filter(|program| program.close).collect();
        if chosen.is_empty() {
            return;
        }
        let limits = OffLimits::read();
        let list: Vec<_> = chosen
            .into_iter()
            // A lista fica num arquivo: confere de novo antes de fechar.
            .filter(|program| can_close(&program.path, &limits))
            .filter(|program| !same_program(&program.path, game))
            .map(|program| Stopped {
                memory_bytes: self.memory(&program.path),
                state: if has_window(&program.path) {
                    Stop::Asked
                } else {
                    Stop::NotOpen
                },
                path: program.path.clone(),
                name: program.name.clone(),
            })
            .collect();
        let asked: Vec<_> = list
            .iter()
            .filter(|program| program.state == Stop::Asked)
            .map(|program| program.path.clone())
            .collect();
        if self.note(|active| active.programs = list).is_err() {
            let _ = self.note(|active| active.programs.clear());
            return;
        }
        // Todos ao mesmo tempo, para a espera ser uma só.
        std::thread::scope(|scope| {
            for path in &asked {
                scope.spawn(move || {
                    let closed = ask_to_close(path, || self.lock().closing);
                    let _ = self.note(|active| {
                        for program in &mut active.programs {
                            if program.path == *path {
                                program.state = if closed { Stop::Closed } else { Stop::Stayed };
                            }
                        }
                    });
                });
            }
        });
    }

    fn undo(&self) {
        let Some(active) = self.lock().saved.active.clone() else {
            return;
        };
        let mut problems = Vec::new();
        if let Some(before) = active.priority_before
            && let Some(app) = RunningApp::again(active.pid, &active.game.path)
            && app.restore_priority(before).is_err()
        {
            problems.push(format!("a prioridade de {}", active.game.name));
        }
        let mut plan_left = None;
        if let Some(plan) = active.plan_before
            && restore_plan(&plan).is_err()
        {
            problems.push("o plano de energia".into());
            plan_left = Some(plan);
        }
        for program in active.programs {
            // Pedido sem resposta: o programa pode ter fechado depois.
            let ours = program.state != Stop::NotOpen;
            if ours && !self.is_running(&program.path) && reopen(&program.path).is_err() {
                problems.push(program.name);
            }
        }
        let mut shared = self.lock();
        shared.saved.active = None;
        if plan_left.is_some() {
            shared.saved.plan_left = plan_left;
        }
        if !problems.is_empty() {
            shared.problem = Some(format!("Não voltou sozinho: {}.", problems.join(", ")));
        }
        let saved = self.save(&shared);
        if saved.is_err() {
            shared.problem = Some("Desfeito, mas o registro não foi salvo no disco.".into());
        }
        let closing = shared.closing;
        drop(shared);
        if !closing {
            self.panel.flash("Modo Jogo desligado".into());
        }
    }

    fn with_apps<T>(&self, work: impl FnOnce(Vec<pcmon_core::AppSample>) -> T) -> Option<T> {
        let mut reader = self.reader.lock().unwrap_or_else(|e| e.into_inner());
        if reader.is_none() {
            *reader = AppsReader::new().ok();
        }
        // Com os escondidos: muitos ficam só perto do relógio.
        Some(work(reader.as_mut()?.sample(true).ok()?))
    }

    fn memory(&self, path: &Path) -> Option<u64> {
        self.with_apps(|apps| {
            apps.into_iter()
                .find(|app| app.path.as_ref().is_some_and(|p| same_program(p, path)))
                .and_then(|app| app.memory_bytes)
        })?
    }

    fn is_running(&self, path: &Path) -> bool {
        self.with_apps(|apps| {
            apps.iter()
                .any(|app| app.path.as_ref().is_some_and(|p| same_program(p, path)))
        })
        .unwrap_or_else(|| has_window(path))
    }
}

/// A tomada saiu ou voltou no meio do jogo.
fn power_is_stale(active: &Active) -> bool {
    match active.power {
        Step::On => !on_mains(),
        Step::OnBattery => on_mains(),
        _ => false,
    }
}

/// Só volta se o plano ainda é o que o Coolhead pôs.
fn restore_plan(before: &str) -> anyhow::Result<()> {
    if PowerPlan::active()? != PowerPlan::HIGH {
        return Ok(());
    }
    PowerPlan::from_text(before)?.activate()
}

/// Nunca o Windows, antivírus, anti-cheat, driver ou o próprio Coolhead.
pub fn can_close(path: &Path, limits: &OffLimits) -> bool {
    let text = key(path);
    let own = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(key(exe.parent()?)));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.is_absolute()
        && !limits.has(path)
        && !LEFT_ALONE.iter().any(|part| text.contains(part))
        && own.is_some_and(|own| !text.starts_with(&format!(r"{own}\")))
        && !is_anti_cheat(&name)
        && anti_cheat_in_game(path).is_none()
}

/// Ao desinstalar, sem o app aberto.
pub fn undo_left(folder: &Path) {
    let file = folder.join(FILE);
    let Some(mut saved) = load_settings::<Saved>(&file) else {
        return;
    };
    let plan = saved.active.take().and_then(|active| active.plan_before);
    if let Some(plan) = plan.or(saved.plan_left.take()) {
        let _ = restore_plan(&plan);
    }
    let _ = save_settings(&file, &saved);
}

#[derive(Serialize)]
pub struct Listed {
    path: PathBuf,
    name: String,
    close: bool,
    memory_bytes: Option<u64>,
}

#[derive(Serialize)]
struct Choice {
    #[serde(flatten)]
    game: Named,
    on: bool,
}

#[derive(Serialize)]
pub struct Info {
    on: bool,
    priority: bool,
    power: bool,
    has_plan: bool,
    programs: Vec<Listed>,
    games: Vec<Choice>,
    active: Option<Active>,
    working: bool,
    recovered: bool,
    problem: Option<String>,
}

type Shown<'a> = State<'a, Arc<GameMode>>;

async fn run<T: Send + 'static>(
    mode: Shown<'_>,
    work: impl FnOnce(&GameMode) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    let mode = Arc::clone(&mode);
    tauri::async_runtime::spawn_blocking(move || work(&mode))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn game_mode_info(
    mode: Shown<'_>,
    sessions: State<'_, Arc<Sessions>>,
) -> Result<Info, String> {
    let played = sessions.known_games();
    run(mode, move |mode| {
        let shared = mode.lock();
        let (saved, open) = (shared.saved.clone(), shared.open.clone());
        let (working, recovered) = (shared.working, shared.recovered);
        let problem = shared.problem.clone();
        drop(shared);
        let mut games: Vec<Choice> = Vec::new();
        let chosen = mode.panel.chosen_games().into_iter();
        let chosen = chosen.map(|(path, name)| Named { path, name });
        for game in saved
            .games
            .iter()
            .cloned()
            .chain(open.into_iter().map(|open| open.game))
            .chain(chosen)
            .chain(played)
        {
            if !games.iter().any(|g| same_program(&g.game.path, &game.path)) {
                let on = saved
                    .games
                    .iter()
                    .any(|g| same_program(&g.path, &game.path));
                if on || !mode.panel.refuses(&game.path) {
                    games.push(Choice { game, on });
                }
            }
        }
        let memory = mode
            .with_apps(|apps| {
                let find = |path: &Path| {
                    apps.iter()
                        .find(|app| app.path.as_ref().is_some_and(|p| same_program(p, path)))
                        .and_then(|app| app.memory_bytes)
                };
                saved
                    .programs
                    .iter()
                    .map(|program| find(&program.path))
                    .collect()
            })
            .unwrap_or_else(|| vec![None; saved.programs.len()]);
        let programs = saved.programs.into_iter().zip(memory);
        Ok(Info {
            on: saved.on,
            priority: saved.priority,
            power: saved.power,
            has_plan: PowerPlan::HIGH.exists(),
            programs: programs
                .map(|(program, memory_bytes)| Listed {
                    path: program.path,
                    name: program.name,
                    close: program.close,
                    memory_bytes,
                })
                .collect(),
            games,
            active: saved.active,
            working,
            recovered,
            problem,
        })
    })
    .await
}

/// Programas abertos que podem entrar na lista. Nenhum vem escolhido.
#[tauri::command]
pub async fn game_mode_programs(mode: Shown<'_>) -> Result<Vec<Listed>, String> {
    run(mode, |mode| {
        let limits = OffLimits::read();
        let shared = mode.lock();
        let mut taken: Vec<_> = shared.open.iter().map(|o| o.game.path.clone()).collect();
        taken.extend(shared.saved.programs.iter().map(|p| p.path.clone()));
        taken.extend(shared.saved.games.iter().map(|g| g.path.clone()));
        drop(shared);
        let list = mode.with_apps(|apps| {
            apps.into_iter()
                .filter(|app| app.windows > 0 && app.kind != AppKind::Game)
                .filter_map(|app| {
                    Some(Listed {
                        path: app.path?,
                        name: app.name,
                        close: false,
                        memory_bytes: app.memory_bytes,
                    })
                })
                .filter(|app| !taken.iter().any(|path| same_program(path, &app.path)))
                .filter(|app| can_close(&app.path, &limits))
                .collect()
        });
        Ok(list.unwrap_or_default())
    })
    .await
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    /// A chave geral.
    All,
    Priority,
    Power,
}

/// Vale na próxima vez que ligar; a chave geral vale já.
#[tauri::command]
pub async fn set_game_mode(mode: Shown<'_>, part: Part, on: bool) -> Result<(), String> {
    run(mode, move |mode| {
        mode.change(|shared| match part {
            Part::All => shared.saved.on = on,
            Part::Priority => shared.saved.priority = on,
            Part::Power => shared.saved.power = on,
        })
    })
    .await
}

#[tauri::command]
pub async fn set_game_mode_game(mode: Shown<'_>, game: Named, on: bool) -> Result<(), String> {
    run(mode, move |mode| {
        mode.change(|shared| {
            let games = &mut shared.saved.games;
            games.retain(|other| !same_program(&other.path, &game.path));
            if on {
                games.push(game);
            }
        })
    })
    .await
}

/// `close` nulo tira da lista.
#[tauri::command]
pub async fn set_game_mode_program(
    mode: Shown<'_>,
    program: Named,
    close: Option<bool>,
) -> Result<(), String> {
    run(mode, move |mode| {
        if close == Some(true) && !can_close(&program.path, &OffLimits::read()) {
            anyhow::bail!("o Coolhead não fecha este programa");
        }
        mode.change(|shared| {
            let programs = &mut shared.saved.programs;
            let Named { path, name } = program;
            let place = programs.iter().position(|p| same_program(&p.path, &path));
            match (place, close) {
                (Some(place), Some(close)) => programs[place].close = close,
                (Some(place), None) => {
                    programs.remove(place);
                }
                (None, Some(close)) => programs.push(Program { path, name, close }),
                (None, None) => {}
            }
        })
    })
    .await
}

/// "Desfazer agora": neste jogo, só liga de novo quando ele abrir outra vez.
#[tauri::command]
pub async fn undo_game_mode(mode: Shown<'_>) -> Result<(), String> {
    run(mode, |mode| {
        mode.change(|shared| {
            shared.dismissed = shared.saved.active.as_ref().map(|active| active.pid);
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(pid: u32, path: &str) -> OpenGame {
        OpenGame {
            pid,
            game: Named {
                path: path.into(),
                name: "Jogo".into(),
            },
        }
    }

    fn shared() -> Shared {
        Shared {
            saved: Saved::default(),
            open: vec![game(1, r"C:\a.exe"), game(2, r"C:\b.exe")],
            dismissed: None,
            test: None,
            working: false,
            closing: false,
            recovered: false,
            problem: None,
        }
    }

    #[test]
    fn it_only_turns_on_for_the_chosen_games() {
        let mut state = shared();
        assert_eq!(state.wanted(), None);
        state.saved.games.push(game(0, r"c:\B.exe").game);
        assert_eq!(state.wanted(), None);
        state.saved.on = true;
        assert_eq!(state.wanted().unwrap().pid, 2);
        state.dismissed = Some(2);
        assert_eq!(state.wanted(), None);
        state.dismissed = None;
        state.closing = true;
        assert_eq!(state.wanted(), None);
    }

    /// Sem a chave geral, o teste liga e desliga só o jogo dele.
    #[test]
    fn a_test_decides_for_its_game() {
        let mut state = shared();
        state.test = Some((r"C:\A.exe".into(), true));
        assert_eq!(state.wanted().unwrap().pid, 1);
        state.saved.on = true;
        state.saved.games = vec![game(0, r"C:\a.exe").game];
        state.test = Some((r"C:\a.exe".into(), false));
        assert_eq!(state.wanted(), None);
    }

    #[test]
    fn some_programs_are_never_closed() {
        let limits = OffLimits::read();
        for path in [
            r"C:\Windows\explorer.exe",
            r"C:\Program Files\NVIDIA Corporation\NVIDIA app\CEF\NVIDIA app.exe",
            r"C:\Program Files\WindowsApps\App_1.0\app.exe",
            r"C:\Program Files\Riot Vanguard\vgtray.exe",
            "solto.exe",
        ] {
            assert!(!can_close(Path::new(path), &limits), "{path}");
        }
        assert!(!can_close(&std::env::current_exe().unwrap(), &limits));
        assert!(can_close(Path::new(r"X:\Conversa\conversa.exe"), &limits));
    }

    #[test]
    fn an_old_or_empty_file_opens_with_everything_off() {
        let saved: Saved = serde_json::from_str("{}").unwrap();
        assert!(!saved.on && saved.games.is_empty() && saved.programs.is_empty());
    }
}
