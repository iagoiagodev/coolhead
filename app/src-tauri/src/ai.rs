//! Conexão com as IAs deste PC. Elas leem e pedem um teste; quem permite é a pessoa, na janela.

pub mod answers;
pub mod apps;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use answers::{Privacy, Readings, part_name};
use apps::{AiKind, Places};
use pcmon_bench::{Bench, Part, RunEnd, View};
use pcmon_core::{
    AiAnswer, AiCall, AiClient, AiQuestion, AiTestPart, AppsReader, Snapshot, SystemInfo, ai_pipe,
    load_settings, read_system_info, save_settings, serve_ai,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, UserAttentionType};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;

use crate::tray;

const PATIENCE: Duration = Duration::from_secs(120);
/// Depois de um não, a mesma IA espera para pedir de novo.
const REST_MS: u64 = 30_000;
const REASON_LENGTH: usize = 200;
/// De quanto em quanto tempo o "falou às" vai para o disco.
const SAVE_EVERY_MS: u64 = 60_000;

const OFF: &str =
    "A conexão com IA está desligada no Coolhead. A pessoa liga em Ajustes, Conectar IA.";
const BLOCKED: &str =
    "A pessoa desconectou esta IA do Coolhead. Ela reconecta em Ajustes, Conectar IA.";
const NO_SENSORS: &str = "O Coolhead ainda não tem leituras. Tente de novo em alguns segundos.";

/// Última vez que a IA falou com o app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Seen {
    at: u64,
    what: What,
    /// Como ela se apresenta. Só aparece para as IAs que o Coolhead não conhece.
    name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum What {
    Sensors,
    Parts,
    Programs,
    Results,
    Test,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Link {
    /// A pessoa clicou em Conectar.
    started: bool,
    /// A pessoa clicou em Desconectar. Vale mesmo se a IA ainda estiver aberta.
    blocked: bool,
    seen: Option<Seen>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: bool,
    links: BTreeMap<AiKind, Link>,
}

#[derive(Debug, Clone, PartialEq)]
enum Stage {
    Waiting,
    Refused,
    Expired,
    Allowed { end: Option<RunEnd> },
    Failed(String),
}

#[derive(Debug, Clone)]
struct Request {
    id: u64,
    kind: AiKind,
    name: String,
    parts: Vec<Part>,
    reason: String,
    /// Quando mudou de estado pela última vez.
    changed_ms: u64,
    stage: Stage,
}

#[derive(Default)]
struct Inner {
    saved: Saved,
    readings: Readings,
    request: Option<Request>,
    /// Por que o canal não abriu.
    problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Notice {
    Changed,
    Request,
}

pub struct Ai {
    inner: Mutex<Inner>,
    /// Uma mudança de configuração por vez.
    editing: Mutex<()>,
    places: Option<Places>,
    folder: PathBuf,
    command: PathBuf,
    bench: Arc<Bench>,
    privacy: Privacy,
    system: OnceLock<SystemInfo>,
    notify: Box<dyn Fn(Notice) + Send + Sync>,
}

impl Ai {
    fn new(
        places: Option<Places>,
        folder: PathBuf,
        command: PathBuf,
        bench: Arc<Bench>,
        notify: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Arc<Self> {
        let saved = load_settings(&folder.join("ia.json")).unwrap_or_default();
        Arc::new(Self {
            inner: Mutex::new(Inner {
                saved,
                ..Default::default()
            }),
            editing: Mutex::new(()),
            places,
            folder,
            command,
            bench,
            privacy: Privacy::of_user(),
            system: OnceLock::new(),
            notify: Box::new(notify),
        })
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    fn save(&self, inner: &Inner) -> Result<(), String> {
        save_settings(&self.folder.join("ia.json"), &inner.saved)
            .map_err(|_| "Não consegui salvar esta escolha no disco.".into())
    }

    /// `None` quando os sensores pararam.
    pub fn add_snapshot(&self, snapshot: Option<&Snapshot>) {
        self.inner().readings.add(snapshot);
    }

    /// Guarda como acabou o teste que a IA pediu, antes que outro comece.
    pub fn test_changed(&self, view: &View) {
        if let Some(Request {
            stage: Stage::Allowed { end: end @ None },
            ..
        }) = &mut self.inner().request
            && view.run.is_none()
        {
            end.clone_from(&view.end);
        }
    }

    fn answer(self: &Arc<Self>, call: AiCall) -> AiAnswer {
        let kind = kind_of(&call.client);
        let name = clean_name(&call.client.name);
        let what = match call.question {
            AiQuestion::Sensors => What::Sensors,
            AiQuestion::Parts => What::Parts,
            AiQuestion::Programs => What::Programs,
            AiQuestion::TestResults => What::Results,
            AiQuestion::RequestTest { .. } | AiQuestion::TestProgress => What::Test,
        };
        if let Err(text) = self.greet(kind, &name, what) {
            return no(text);
        }
        match call.question {
            AiQuestion::Sensors => match self.inner().readings.sensors(&self.privacy) {
                Some(text) => yes(text),
                None => no(NO_SENSORS),
            },
            AiQuestion::Parts => {
                let info = self.system.get_or_init(read_system_info);
                yes(answers::parts(info, &self.privacy))
            }
            AiQuestion::Programs => match read_programs() {
                Ok(apps) => yes(answers::programs(&apps, &self.privacy)),
                Err(_) => no("Não consegui ler os programas abertos."),
            },
            AiQuestion::TestResults => match self.bench.store().list() {
                Ok(list) => yes(answers::results(&list, now_ms(), &self.privacy)),
                Err(_) => no("Não consegui ler os testes salvos."),
            },
            AiQuestion::RequestTest { parts, reason } => self.request(kind, name, &parts, &reason),
            AiQuestion::TestProgress => self.progress(kind, &name),
        }
    }

    /// Confere se a IA pode falar e anota que falou.
    fn greet(&self, kind: AiKind, name: &str, what: What) -> Result<(), &'static str> {
        let mut inner = self.inner();
        if !inner.saved.on {
            return Err(OFF);
        }
        let link = inner.saved.links.entry(kind).or_default();
        if link.blocked {
            return Err(BLOCKED);
        }
        let at = now_ms();
        let fresh = link
            .seen
            .as_ref()
            .is_some_and(|seen| at.saturating_sub(seen.at) < SAVE_EVERY_MS && seen.what == what);
        if !fresh {
            link.seen = Some(Seen {
                at,
                what,
                name: name.to_owned(),
            });
            let _ = self.save(&inner);
            drop(inner);
            (self.notify)(Notice::Changed);
        }
        Ok(())
    }

    fn request(
        self: &Arc<Self>,
        kind: AiKind,
        name: String,
        parts: &[AiTestPart],
        reason: &str,
    ) -> AiAnswer {
        let parts: Vec<Part> = [
            (AiTestPart::Cpu, Part::Cpu),
            (AiTestPart::Gpu, Part::Gpu),
            (AiTestPart::Memory, Part::Memory),
            (AiTestPart::Disk, Part::Disk),
        ]
        .into_iter()
        .filter(|(asked, _)| parts.is_empty() || parts.contains(asked))
        .map(|(_, part)| part)
        .collect();
        if self.bench.is_running() {
            return no("Já existe um teste em andamento no Coolhead. Espere ele terminar.");
        }
        let id;
        {
            let mut inner = self.inner();
            // A pessoa pode ter desligado a conexão neste meio tempo.
            if !inner.saved.on {
                return no(OFF);
            }
            let now = now_ms();
            if let Some(last) = &inner.request {
                match last.stage {
                    Stage::Waiting => {
                        return no("Já existe um pedido esperando a resposta da pessoa.");
                    }
                    Stage::Refused | Stage::Expired
                        if (last.kind, &last.name) == (kind, &name)
                            && now.saturating_sub(last.changed_ms) < REST_MS =>
                    {
                        return no(
                            "A pessoa acabou de não permitir. Não peça de novo sem ela querer.",
                        );
                    }
                    _ => {}
                }
            }
            id = inner
                .request
                .as_ref()
                .map_or(now, |last| now.max(last.id + 1));
            inner.request = Some(Request {
                id,
                kind,
                name,
                parts,
                reason: clean_reason(reason),
                changed_ms: now,
                stage: Stage::Waiting,
            });
        }
        let ai = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(PATIENCE);
            ai.close_request(Some(id), Stage::Expired);
        });
        (self.notify)(Notice::Request);
        AiAnswer {
            ok: true,
            text: "O pedido está na tela do Coolhead. A pessoa tem 2 minutos para responder lá. Avise ela e use andamento_do_teste.".into(),
            pending: true,
        }
    }

    /// Fecha o pedido que ainda espera. `None` fecha qualquer um. Devolve se fechou.
    fn close_request(&self, id: Option<u64>, stage: Stage) -> bool {
        let closed = {
            let mut inner = self.inner();
            match &mut inner.request {
                Some(request)
                    if request.stage == Stage::Waiting && id.is_none_or(|id| id == request.id) =>
                {
                    request.stage = stage;
                    request.changed_ms = now_ms();
                    Some(request.clone())
                }
                _ => None,
            }
        };
        if let Some(request) = &closed {
            self.log(request);
            (self.notify)(Notice::Changed);
        }
        closed.is_some()
    }

    fn answer_request(&self, id: u64, allow: bool) -> Result<(), String> {
        let stage = if allow {
            Stage::Allowed { end: None }
        } else {
            Stage::Refused
        };
        // Muda antes de começar: o teste avisa `test_changed` enquanto roda.
        if !self.close_request(Some(id), stage) {
            return Err("O prazo deste pedido já acabou.".into());
        }
        if !allow {
            return Ok(());
        }
        let parts = self.inner().request.as_ref().map(|r| r.parts.clone());
        self.bench.start(&parts.unwrap_or_default()).map_err(|e| {
            let text = e.to_string();
            if let Some(request) = &mut self.inner().request {
                request.stage = Stage::Failed(text.clone());
            }
            format!("O teste não começou: {text}.")
        })
    }

    fn progress(&self, kind: AiKind, name: &str) -> AiAnswer {
        let request = self.inner().request.clone();
        let Some(request) = request.filter(|last| last.kind == kind && last.name == name) else {
            return no("Você ainda não pediu nenhum teste.");
        };
        let wait = |text: String| AiAnswer {
            ok: true,
            text,
            pending: true,
        };
        match request.stage {
            Stage::Waiting => wait("A pessoa ainda não respondeu ao pedido no Coolhead.".into()),
            Stage::Refused => yes("A pessoa recusou o teste. Não peça de novo sem ela querer."),
            Stage::Expired => yes("Ninguém respondeu em 2 minutos, então o pedido foi recusado."),
            Stage::Failed(reason) => no(format!("O teste não começou: {reason}.")),
            Stage::Allowed { end: None } => wait(match self.bench.view().run {
                Some(run) => format!(
                    "A pessoa permitiu. Testando {}, parte {} de {}. Faltam uns {:.0} segundos.",
                    part_name(run.queue[run.current].part),
                    run.current + 1,
                    run.queue.len(),
                    (run.total_s - run.elapsed_s).max(1.0),
                ),
                None => "A pessoa permitiu. O teste está começando.".into(),
            }),
            Stage::Allowed { end: Some(end) } => {
                let how = match end {
                    RunEnd::Finished => "O teste terminou.".to_owned(),
                    RunEnd::Stopped => "A pessoa parou o teste antes do fim.".to_owned(),
                    RunEnd::TooHot { part } => format!(
                        "O Coolhead parou o teste: {} chegou no limite de temperatura.",
                        part_name(part)
                    ),
                    // O motivo técnico pode ter um caminho de arquivo.
                    RunEnd::Failed { part, .. } => {
                        format!("O teste falhou em: {}.", part_name(part))
                    }
                };
                let mut done = self.bench.store().list().unwrap_or_default();
                done.retain(|outcome| {
                    outcome.id >= request.changed_ms
                        && request.parts.contains(&outcome.score.part())
                });
                yes(format!(
                    "{how}\n{}",
                    answers::results(&done, now_ms(), &self.privacy)
                ))
            }
        }
    }

    /// Registro local dos pedidos, uma linha para cada.
    fn log(&self, request: &Request) {
        let answer = match request.stage {
            Stage::Refused => "recusado",
            Stage::Expired => "sem resposta",
            _ => "permitido",
        };
        let line = serde_json::json!({
            "quando": request.changed_ms,
            "ia": request.kind,
            "nome": request.name,
            "pedido": "teste",
            "pecas": request.parts,
            "motivo": request.reason,
            "resposta": answer,
        });
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.folder.join("ia-pedidos.jsonl"));
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{line}");
        }
    }

    fn set_on(&self, on: bool) -> Result<(), String> {
        {
            let mut inner = self.inner();
            inner.saved.on = on;
            self.save(&inner)?;
        }
        if !on {
            self.close_request(None, Stage::Refused);
        }
        Ok(())
    }

    fn connect(&self, kind: AiKind) -> Result<(), String> {
        let _editing = self.editing.lock().unwrap();
        {
            let mut inner = self.inner();
            inner.saved.links.insert(
                kind,
                Link {
                    started: true,
                    ..Default::default()
                },
            );
            self.save(&inner)?;
        }
        if !Places::is_automatic(kind) {
            return Ok(());
        }
        if !self.command.is_file() {
            return Err("Falta o coolhead-mcp.exe na pasta do Coolhead. Instale de novo.".into());
        }
        let places = self.places.as_ref().ok_or("Não achei a sua pasta.")?;
        places
            .connect(kind, &self.command)
            .map_err(|e| format!("Não consegui adicionar sozinho: {e}."))
    }

    fn disconnect(&self, kind: AiKind) -> Result<(), String> {
        let _editing = self.editing.lock().unwrap();
        let asking = {
            let mut inner = self.inner();
            inner.saved.links.insert(
                kind,
                Link {
                    blocked: true,
                    ..Default::default()
                },
            );
            self.save(&inner)?;
            inner
                .request
                .as_ref()
                .filter(|request| request.kind == kind)
                .map(|request| request.id)
        };
        if asking.is_some() {
            self.close_request(asking, Stage::Refused);
        }
        let Some(places) = self.places.as_ref().filter(|_| Places::is_automatic(kind)) else {
            return Ok(());
        };
        places.disconnect(kind).map_err(|e| {
            format!("Esta IA já não lê mais nada, mas a conexão continua na lista dela: {e}.")
        })
    }

    fn info(&self) -> AiInfo {
        let inner = self.inner();
        let (saved, problem) = (inner.saved.clone(), inner.problem.clone());
        let request = inner
            .request
            .as_ref()
            .filter(|request| request.stage == Stage::Waiting)
            .map(|request| RequestInfo {
                id: request.id,
                kind: request.kind,
                name: request.name.clone(),
                parts: request.parts.clone(),
                seconds: request.parts.iter().map(|p| self.bench.seconds(*p)).sum(),
                reason: request.reason.clone(),
            });
        drop(inner);
        let apps = [
            AiKind::Claude,
            AiKind::ClaudeCode,
            AiKind::Codex,
            AiKind::Openbot,
            AiKind::Other,
        ]
        .into_iter()
        .filter_map(|kind| {
            let places = self.places.as_ref()?;
            let (name, two) = places.find(kind)?;
            let configured = places.is_configured(kind, &self.command);
            let link = saved.links.get(&kind).cloned().unwrap_or_default();
            let ready = configured || !Places::is_automatic(kind);
            let state = if link.blocked || !ready {
                LinkState::Free
            } else if link.seen.is_some() {
                LinkState::Connected
            } else if link.started || configured {
                LinkState::Waiting
            } else {
                LinkState::Free
            };
            Some(AppInfo {
                kind,
                name,
                two,
                state,
                configured,
                seen: link.seen,
            })
        })
        .collect();
        AiInfo {
            on: saved.on,
            problem,
            command: self.command.to_string_lossy().into_owned(),
            apps,
            request,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum LinkState {
    Free,
    Waiting,
    Connected,
}

#[derive(Debug, Serialize)]
struct AppInfo {
    kind: AiKind,
    name: &'static str,
    /// São dois programas com a mesma configuração.
    two: bool,
    state: LinkState,
    /// A entrada do Coolhead está mesmo gravada.
    configured: bool,
    seen: Option<Seen>,
}

#[derive(Debug, Serialize)]
struct RequestInfo {
    /// Quando chegou, em ms.
    id: u64,
    kind: AiKind,
    name: String,
    parts: Vec<Part>,
    seconds: f64,
    reason: String,
}

#[derive(Debug, Serialize)]
pub struct AiInfo {
    on: bool,
    problem: Option<String>,
    command: String,
    apps: Vec<AppInfo>,
    request: Option<RequestInfo>,
}

fn yes(text: impl Into<String>) -> AiAnswer {
    AiAnswer {
        ok: true,
        text: text.into(),
        pending: false,
    }
}

fn no(text: impl Into<String>) -> AiAnswer {
    AiAnswer {
        ok: false,
        ..yes(text)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

fn read_programs() -> anyhow::Result<Vec<pcmon_core::AppSample>> {
    let mut reader = AppsReader::new()?;
    // O uso de cada programa é a diferença entre duas leituras.
    std::thread::sleep(Duration::from_secs(1));
    reader.sample(false)
}

fn kind_of(client: &AiClient) -> AiKind {
    let name = client.name.to_lowercase();
    let has = |part| name.contains(part);
    if client.from_openbot {
        AiKind::Openbot
    } else if has("claude-code") {
        AiKind::ClaudeCode
    } else if has("claude") || name.starts_with("local-agent-mode") {
        AiKind::Claude
    } else if has("codex") || has("chatgpt") || has("openai") {
        AiKind::Codex
    } else {
        AiKind::Other
    }
}

fn clean_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || " -_.".contains(*c))
        .take(40)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Uma linha curta, sem links nem letras invisíveis. Vazio quando a IA não disse nada.
fn clean_reason(reason: &str) -> String {
    let visible: String = reason
        .chars()
        .map(|c| match c {
            '"' | '“' | '”' | '«' | '»' => '\'',
            _ if c.is_whitespace() => ' ',
            _ => c,
        })
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
        })
        .collect();
    let words: Vec<&str> = visible
        .split_whitespace()
        .map(|word| {
            let lower = word.to_lowercase();
            let link = lower.contains("://")
                || [
                    "www.", ".com", ".net", ".org", ".br", ".io", ".gg", ".ly", ".me",
                ]
                .iter()
                .any(|part| lower.contains(part));
            if link { "(link removido)" } else { word }
        })
        .collect();
    let text = words.join(" ");
    if text.chars().count() <= REASON_LENGTH {
        return text;
    }
    let short: String = text.chars().take(REASON_LENGTH - 1).collect();
    format!("{}…", short.trim_end())
}

pub fn open(app: &AppHandle, bench: Arc<Bench>) -> anyhow::Result<Arc<Ai>> {
    let folder = app.path().app_data_dir()?;
    let handle = app.clone();
    let ai = Ai::new(
        Places::of_user(folder.join("copias")),
        folder,
        std::env::current_exe()?.with_file_name("coolhead-mcp.exe"),
        bench,
        move |notice| {
            let _ = handle.emit("ai", ());
            if notice == Notice::Request {
                show_request(&handle);
            }
        },
    );
    let answering = Arc::clone(&ai);
    // Fica sempre aberto; desligado, só responde que está desligado.
    let opened = ai_pipe().and_then(|name| serve_ai(&name, move |call| answering.answer(call)));
    if opened.is_err() {
        ai.inner().problem =
            Some("A conexão não abriu. Veja se há outro Coolhead aberto e abra de novo.".into());
    }
    Ok(ai)
}

/// Traz a janela para a frente, menos por cima de um jogo em tela cheia.
fn show_request(app: &AppHandle) {
    // SAFETY: são chamadas sem ponteiro nosso.
    let full_screen = unsafe {
        let _ = MessageBeep(MB_ICONASTERISK);
        SHQueryUserNotificationState()
    }
    .is_ok_and(|state| {
        [
            QUNS_BUSY,
            QUNS_RUNNING_D3D_FULL_SCREEN,
            QUNS_PRESENTATION_MODE,
        ]
        .contains(&state)
    });
    if !full_screen {
        return tray::show(app);
    }
    // Na bandeja não há o que piscar: ela volta para a barra de tarefas primeiro.
    tray::show_in_taskbar(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.request_user_attention(Some(UserAttentionType::Critical));
    }
}

type Answer<T> = Result<T, String>;

#[tauri::command(async)]
pub fn ai_info(ai: State<Arc<Ai>>) -> AiInfo {
    ai.info()
}

#[tauri::command(async)]
pub fn set_ai_on(ai: State<Arc<Ai>>, on: bool) -> Answer<()> {
    ai.set_on(on)
}

#[tauri::command(async)]
pub fn connect_ai(ai: State<Arc<Ai>>, kind: AiKind) -> Answer<()> {
    ai.connect(kind)
}

#[tauri::command(async)]
pub fn disconnect_ai(ai: State<Arc<Ai>>, kind: AiKind) -> Answer<()> {
    ai.disconnect(kind)
}

#[tauri::command(async)]
pub fn answer_ai_request(ai: State<Arc<Ai>>, id: u64, allow: bool) -> Answer<()> {
    ai.answer_request(id, allow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcmon_bench::{BenchStore, Durations};
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Pc {
        ai: Arc<Ai>,
        requests: Arc<AtomicU32>,
        folder: PathBuf,
    }

    fn pc(name: &str) -> Pc {
        let folder =
            std::env::temp_dir().join(format!("coolhead-ai-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let command = folder.join("coolhead-mcp.exe");
        std::fs::write(&command, "").unwrap();
        let bench = Bench::new(
            BenchStore::open(folder.join("testes")).unwrap(),
            folder.clone(),
            Durations::default(),
            || {},
        );
        let requests = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&requests);
        let ai = Ai::new(
            Some(apps::tests::places(&format!("ai-{name}"))),
            folder.clone(),
            command,
            bench,
            move |notice| {
                if notice == Notice::Request {
                    count.fetch_add(1, Ordering::Relaxed);
                }
            },
        );
        Pc {
            ai,
            requests,
            folder,
        }
    }

    fn call(name: &str, question: AiQuestion) -> AiCall {
        AiCall {
            client: AiClient {
                name: name.into(),
                from_openbot: false,
            },
            question,
        }
    }

    fn ask_test(reason: &str) -> AiQuestion {
        AiQuestion::RequestTest {
            parts: vec![AiTestPart::Disk, AiTestPart::Cpu, AiTestPart::Disk],
            reason: reason.into(),
        }
    }

    fn state(ai: &Ai, kind: AiKind) -> LinkState {
        let apps = ai.info().apps;
        apps.iter().find(|app| app.kind == kind).unwrap().state
    }

    #[test]
    fn starts_off_and_reads_nothing() {
        let Pc { ai, requests, .. } = pc("desligado");
        for question in [AiQuestion::Sensors, AiQuestion::Parts, ask_test("a")] {
            let answer = ai.answer(call("claude-ai", question));
            assert!(!answer.ok);
            assert_eq!(answer.text, OFF);
        }
        assert_eq!(requests.load(Ordering::Relaxed), 0);
        assert!(ai.info().request.is_none());
    }

    #[test]
    fn connected_only_after_the_ai_speaks() {
        let Pc { ai, folder, .. } = pc("conectado");
        ai.set_on(true).unwrap();
        assert_eq!(state(&ai, AiKind::Other), LinkState::Free);
        ai.connect(AiKind::Other).unwrap();
        assert_eq!(state(&ai, AiKind::Other), LinkState::Waiting);
        assert!(ai.answer(call("Outra<b>", AiQuestion::TestResults)).ok);
        assert_eq!(state(&ai, AiKind::Other), LinkState::Connected);
        assert_eq!(
            ai.info().apps.last().unwrap().seen.as_ref().unwrap().name,
            "Outrab"
        );
        // Continua valendo na próxima vez que o app abrir.
        let saved: Saved = load_settings(&folder.join("ia.json")).unwrap();
        assert!(saved.on && saved.links[&AiKind::Other].seen.is_some());

        ai.disconnect(AiKind::Other).unwrap();
        assert_eq!(state(&ai, AiKind::Other), LinkState::Free);
        let answer = ai.answer(call("Outra", AiQuestion::TestResults));
        assert_eq!(answer.text, BLOCKED);
        assert_eq!(state(&ai, AiKind::Other), LinkState::Free);
    }

    #[test]
    fn test_waits_for_the_person() {
        let Pc {
            ai,
            requests,
            folder,
        } = pc("pedido");
        ai.set_on(true).unwrap();
        let progress = || ai.answer(call("claude-ai", AiQuestion::TestProgress));
        assert!(!progress().ok);
        assert!(
            ai.answer(call("claude-ai", ask_test("Está \"lento\"")))
                .pending
        );
        assert_eq!(requests.load(Ordering::Relaxed), 1);
        assert!(progress().pending);
        assert!(!ai.bench.is_running());
        let request = ai.info().request.unwrap();
        assert_eq!(request.parts, [Part::Cpu, Part::Disk]);
        assert_eq!(request.reason, "Está 'lento'");

        // Um por vez, e outra IA não vê o pedido desta.
        assert!(!ai.answer(call("outra", ask_test("b"))).ok);
        assert!(!ai.answer(call("outra", AiQuestion::TestProgress)).ok);

        ai.answer_request(request.id, false).unwrap();
        let answer = progress();
        assert!(!answer.pending && answer.text.contains("recusou"));
        // Não dá para permitir depois, nem insistir na hora.
        assert!(ai.answer_request(request.id, true).is_err());
        assert!(!ai.answer(call("claude-ai", ask_test("c"))).ok);
        assert!(!ai.bench.is_running());

        // Sem resposta, recusa.
        assert!(ai.answer(call("outra", ask_test("d"))).pending);
        let id = ai.info().request.unwrap().id;
        assert!(!ai.close_request(Some(id - 1), Stage::Expired));
        assert!(ai.close_request(Some(id), Stage::Expired));
        assert!(ai.answer_request(id, true).is_err());

        // Desligar a conexão recusa o que estava esperando.
        ai.inner().request = None;
        assert!(ai.answer(call("outra", ask_test("e"))).pending);
        ai.set_on(false).unwrap();
        assert!(ai.info().request.is_none());
        let log = std::fs::read_to_string(folder.join("ia-pedidos.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 3);
        assert!(!ai.bench.is_running());
    }

    #[test]
    fn the_end_belongs_to_the_requested_test() {
        let Pc { ai, .. } = pc("fim");
        ai.set_on(true).unwrap();
        ai.answer(call("claude-ai", ask_test("a")));
        // Permitido, sem começar a carga de verdade.
        ai.close_request(None, Stage::Allowed { end: None });
        let progress = || ai.answer(call("claude-ai", AiQuestion::TestProgress));
        assert!(progress().pending);
        ai.test_changed(&View {
            run: None,
            end: Some(RunEnd::Stopped),
        });
        ai.test_changed(&View {
            run: None,
            end: Some(RunEnd::Finished),
        });
        let answer = progress();
        assert!(!answer.pending && answer.text.contains("parou o teste"));
    }

    #[test]
    fn reason_is_plain_text() {
        assert_eq!(
            clean_reason(" veja\nhttps://x.y/z e \u{202e}WWW.a.b \u{200b}agora "),
            "veja (link removido) e (link removido) agora"
        );
        assert_eq!(clean_reason(" \n "), "");
        let long = clean_reason(&"á".repeat(500));
        assert_eq!(long.chars().count(), REASON_LENGTH);
    }

    #[test]
    fn ais_are_told_apart() {
        let kind = |name: &str, from_openbot| {
            kind_of(&AiClient {
                name: name.into(),
                from_openbot,
            })
        };
        assert_eq!(kind("claude-ai", false), AiKind::Claude);
        assert_eq!(kind("local-agent-mode-coolhead", false), AiKind::Claude);
        assert_eq!(kind("claude-code", false), AiKind::ClaudeCode);
        assert_eq!(kind("claude-code", true), AiKind::Openbot);
        assert_eq!(kind("codex-mcp-client", false), AiKind::Codex);
        assert_eq!(kind("", false), AiKind::Other);
    }
}
