//! Conexão com as IAs deste PC. Elas leem, pedem um teste e propõem ajustes; quem permite é a
//! pessoa, na janela.

pub mod answers;
pub mod apps;
pub mod plan;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use answers::{Privacy, Readings, part_name};
use apps::{AiKind, Places};
use pcmon_bench::{Bench, Part, RunEnd, View};
use pcmon_core::{
    AiAnswer, AiCall, AiClient, AiPlanItem, AiQuestion, AiTestPart, AppsReader, Snapshot,
    SystemInfo, ai_pipe, load_settings, read_system_info, save_settings, serve_ai,
};
use pcmon_tweaks::{Outcome, Status, Tweak};
use plan::{Applied, Item, Tuning};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, UserAttentionType};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;

use crate::comparison::Comparisons;
use crate::tray;
use crate::tweaks::Tweaks;

const PATIENCE: Duration = Duration::from_secs(120);
/// Um plano tem mais para ler.
const PLAN_PATIENCE: Duration = Duration::from_secs(600);
/// Quanto as IAs esperam para pedir de novo depois de um, dois e três ou mais nãos seguidos. Vale
/// para todas: o nome é a própria IA que diz, e ela pode trocar.
const REST: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
];
const REASON_LENGTH: usize = 200;
/// De quanto em quanto tempo o "falou às" vai para o disco.
const SAVE_EVERY_MS: u64 = 60_000;

const OFF: &str =
    "A conexão com IA está desligada no Coolhead. A pessoa liga em Ajustes, Conectar IA.";
const BLOCKED: &str =
    "A pessoa desconectou esta IA do Coolhead. Ela reconecta em Ajustes, Conectar IA.";
const LATE: &str = "O prazo deste pedido já acabou.";
const CHANGING: &str = "O Coolhead está mudando um ajuste agora. Tente de novo em alguns segundos.";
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
    Sessions,
    Test,
    Tweaks,
    Plan,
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
    Applying,
    Applied(Applied),
}

#[derive(Debug, Clone, PartialEq)]
enum Ask {
    Test { parts: Vec<Part>, reason: String },
    Plan(Vec<Item>),
}

#[derive(Debug, Clone)]
struct Request {
    id: u64,
    kind: AiKind,
    name: String,
    ask: Ask,
    /// Quando mudou de estado pela última vez.
    changed_ms: u64,
    /// Até quando espera a pessoa.
    until: Instant,
    /// O Windows não deixou criar o ponto de restauração: falta ligar a Proteção do Sistema.
    protection_off: bool,
    stage: Stage,
}

#[derive(Default)]
struct Inner {
    saved: Saved,
    readings: Readings,
    request: Option<Request>,
    /// Nãos seguidos, e até quando as IAs não pedem mais nada.
    refusals: usize,
    rest_until: Option<Instant>,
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
    tuning: Box<dyn Tuning>,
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
        tuning: Box<dyn Tuning>,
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
            tuning,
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
            AiQuestion::Sessions => What::Sessions,
            AiQuestion::RequestTest { .. } | AiQuestion::TestProgress => What::Test,
            AiQuestion::Tweaks => What::Tweaks,
            AiQuestion::ProposePlan { .. } | AiQuestion::PlanProgress => What::Plan,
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
            AiQuestion::Sessions => yes(crate::sessions::for_ai(
                &self.folder,
                now_ms(),
                &self.privacy,
            )),
            AiQuestion::RequestTest { parts, reason } => self.request(kind, name, &parts, &reason),
            AiQuestion::TestProgress => self.progress(kind, &name),
            AiQuestion::Tweaks => match self.tuning.status() {
                Some(status) => {
                    let comparisons = self.tuning.comparisons(&self.privacy);
                    yes(plan::list(&status, comparisons))
                }
                None => no(CHANGING),
            },
            AiQuestion::ProposePlan { items } => self.propose(kind, name, &items),
            AiQuestion::PlanProgress => self.plan_progress(kind, &name),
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
        let ask = Ask::Test {
            parts,
            reason: clean_reason(reason),
        };
        match self.show(kind, name, ask, PATIENCE) {
            Ok(()) => wait(
                "O pedido está na tela do Coolhead. A pessoa tem 2 minutos para responder lá. Avise ela e use andamento_do_teste.",
            ),
            Err(text) => no(text),
        }
    }

    fn propose(self: &Arc<Self>, kind: AiKind, name: String, items: &[AiPlanItem]) -> AiAnswer {
        let Some(status) = self.tuning.status() else {
            return no(CHANGING);
        };
        let shown = plan::check(items, &status).and_then(|items| {
            self.show(kind, name, Ask::Plan(items), PLAN_PATIENCE)
                .map_err(str::to_owned)
        });
        match shown {
            Ok(()) => wait(
                "O plano está na tela do Coolhead, e nada mudou ainda. A pessoa tem 10 minutos para tirar itens, aplicar ou recusar lá. Avise ela e use andamento_do_plano.",
            ),
            Err(text) => no(text),
        }
    }

    /// Põe um pedido na tela. Um por vez, seja teste ou plano.
    fn show(
        self: &Arc<Self>,
        kind: AiKind,
        name: String,
        ask: Ask,
        patience: Duration,
    ) -> Result<(), &'static str> {
        if self.bench.is_running() {
            return Err("Já existe um teste em andamento no Coolhead. Espere ele terminar.");
        }
        let id;
        {
            let mut inner = self.inner();
            // A pessoa pode ter desligado a conexão neste meio tempo.
            if !inner.saved.on {
                return Err(OFF);
            }
            match inner.request.as_ref().map(|last| &last.stage) {
                Some(Stage::Waiting) => {
                    return Err("Já existe um pedido esperando a resposta da pessoa.");
                }
                Some(Stage::Applying) => return Err(CHANGING),
                _ => {}
            }
            let now = Instant::now();
            if inner.rest_until.is_some_and(|until| now < until) {
                return Err("A pessoa acabou de não permitir. Não peça de novo sem ela querer.");
            }
            let at = now_ms();
            id = inner
                .request
                .as_ref()
                .map_or(at, |last| at.max(last.id + 1));
            inner.request = Some(Request {
                id,
                kind,
                name,
                ask,
                changed_ms: at,
                until: now + patience,
                protection_off: false,
                stage: Stage::Waiting,
            });
        }
        self.expire_later(id, patience);
        (self.notify)(Notice::Request);
        Ok(())
    }

    fn expire_later(self: &Arc<Self>, id: u64, patience: Duration) {
        let ai = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(patience);
            // O prazo pode ter recomeçado depois que esta espera começou.
            let late = |last: &Request| last.id == id && last.until <= Instant::now();
            if ai.inner().request.as_ref().is_some_and(late) {
                ai.close_request(Some(id), Stage::Expired);
            }
        });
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
                    let closed = request.clone();
                    if matches!(closed.stage, Stage::Refused | Stage::Expired) {
                        let rest = REST[inner.refusals.min(REST.len() - 1)];
                        inner.refusals += 1;
                        inner.rest_until = Some(Instant::now() + rest);
                    } else {
                        inner.refusals = 0;
                        inner.rest_until = None;
                    }
                    Some(closed)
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
        let parts = match self.inner().request.as_ref().map(|last| &last.ask) {
            Some(Ask::Test { parts, .. }) => parts.clone(),
            // Um plano só vai adiante pelos ajustes escolhidos, em `apply_plan`.
            _ if allow => return Err(LATE.into()),
            _ => Vec::new(),
        };
        let stage = if allow {
            Stage::Allowed { end: None }
        } else {
            Stage::Refused
        };
        // Muda antes de começar: o teste avisa `test_changed` enquanto roda.
        if !self.close_request(Some(id), stage) {
            return Err(LATE.into());
        }
        if !allow {
            return Ok(());
        }
        self.bench.start(&parts).map_err(|e| {
            let text = e.to_string();
            if let Some(request) = &mut self.inner().request {
                request.stage = Stage::Failed(text.clone());
            }
            format!("O teste não começou: {text}.")
        })
    }

    /// Aplica os itens que a pessoa deixou marcados. Só a janela do Coolhead chama.
    fn apply_plan(
        self: &Arc<Self>,
        id: u64,
        chosen: &[Tweak],
        turn_on_protection: bool,
    ) -> Result<Outcome, String> {
        {
            let inner = self.inner();
            let Some(Request {
                ask: Ask::Plan(items),
                ..
            }) = inner.request.as_ref().filter(|last| last.id == id)
            else {
                return Err(LATE.into());
            };
            let known = |tweak: &Tweak| items.iter().any(|item| item.tweak == *tweak);
            if chosen.is_empty() || !chosen.iter().all(known) {
                return Err("Escolha ajustes que estão no plano.".into());
            }
        }
        if !self.close_request(Some(id), Stage::Applying) {
            return Err(LATE.into());
        }
        let result = self.tuning.apply(chosen, turn_on_protection);
        // Falta ligar a Proteção do Sistema: a pessoa decide no mesmo cartão.
        let again = matches!(result, Ok(Outcome::ProtectionOff)) && !turn_on_protection;
        let mut inner = self.inner();
        if let Some(request) = &mut inner.request {
            request.changed_ms = now_ms();
            if again {
                request.protection_off = true;
                request.until = Instant::now() + PLAN_PATIENCE;
                request.stage = Stage::Waiting;
            } else {
                request.stage = Stage::Applied(Applied {
                    chosen: chosen.to_vec(),
                    result: result.clone(),
                });
                self.log(request);
            }
        }
        // Desligada enquanto o Windows pedia a permissão: não sobra pedido na tela.
        let blocked = |last: &Request| {
            let link = inner.saved.links.get(&last.kind);
            link.is_some_and(|link| link.blocked)
        };
        let off = again && (!inner.saved.on || inner.request.as_ref().is_some_and(blocked));
        drop(inner);
        if off {
            self.close_request(Some(id), Stage::Refused);
        } else if again {
            self.expire_later(id, PLAN_PATIENCE);
        }
        (self.notify)(Notice::Changed);
        result
    }

    fn plan_progress(&self, kind: AiKind, name: &str) -> AiAnswer {
        let request = self.inner().request.clone();
        let request = request.filter(|last| last.kind == kind && last.name == name);
        let Some((Ask::Plan(items), stage)) = request.map(|last| (last.ask, last.stage)) else {
            return no("Você não tem nenhum plano no Coolhead.");
        };
        match stage {
            Stage::Waiting => wait("A pessoa ainda não respondeu ao plano no Coolhead."),
            Stage::Applying => wait(
                "A pessoa aceitou. O Coolhead está criando o ponto de restauração e aplicando.",
            ),
            Stage::Refused => {
                yes("A pessoa recusou o plano. Nada mudou. Não peça de novo sem ela querer.")
            }
            Stage::Expired => {
                yes("Ninguém respondeu em 10 minutos, então o plano foi recusado. Nada mudou.")
            }
            Stage::Applied(applied) => yes(plan::result_text(&items, &applied)),
            Stage::Allowed { .. } | Stage::Failed(_) => no("O plano não está mais no Coolhead."),
        }
    }

    fn progress(&self, kind: AiKind, name: &str) -> AiAnswer {
        let request = self.inner().request.clone();
        let Some(request) = request.filter(|last| last.kind == kind && last.name == name) else {
            return no("Você ainda não pediu nenhum teste.");
        };
        let Ask::Test { parts, .. } = &request.ask else {
            return no("Você ainda não pediu nenhum teste.");
        };
        match request.stage {
            Stage::Waiting => wait("A pessoa ainda não respondeu ao pedido no Coolhead."),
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
                    outcome.id >= request.changed_ms && parts.contains(&outcome.score.part())
                });
                yes(format!(
                    "{how}\n{}",
                    answers::results(&done, now_ms(), &self.privacy)
                ))
            }
            Stage::Applying | Stage::Applied(_) => no("Você ainda não pediu nenhum teste."),
        }
    }

    /// Registro local dos pedidos, uma linha para cada.
    fn log(&self, request: &Request) {
        let answer = match request.stage {
            Stage::Refused => "recusado",
            Stage::Expired => "sem resposta",
            Stage::Applied(_) => "terminado",
            _ => "permitido",
        };
        let mut line = serde_json::json!({
            "quando": request.changed_ms,
            "ia": request.kind,
            "nome": request.name,
            "resposta": answer,
        });
        match &request.ask {
            Ask::Test { parts, reason } => {
                line["pedido"] = "teste".into();
                line["pecas"] = serde_json::json!(parts);
                line["motivo"] = reason.as_str().into();
            }
            Ask::Plan(items) => {
                line["pedido"] = "plano".into();
                line["itens"] = serde_json::json!(items);
            }
        }
        if let Stage::Applied(Applied { chosen, result }) = &request.stage {
            line["escolhidos"] = serde_json::json!(chosen);
            line["resultado"] = serde_json::json!(result);
        }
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
            // Ligar de novo é um sim da pessoa.
            (inner.refusals, inner.rest_until) = (0, None);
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
                ask: match &request.ask {
                    Ask::Test { parts, reason } => AskInfo::Test {
                        parts: parts.clone(),
                        seconds: parts.iter().map(|part| self.bench.seconds(*part)).sum(),
                        reason: reason.clone(),
                    },
                    Ask::Plan(items) => AskInfo::Plan {
                        items: items.clone(),
                        protection_off: request.protection_off,
                    },
                },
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
    #[serde(flatten)]
    ask: AskInfo,
}

#[derive(Debug, Serialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
enum AskInfo {
    Test {
        parts: Vec<Part>,
        seconds: f64,
        reason: String,
    },
    Plan {
        items: Vec<Item>,
        protection_off: bool,
    },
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

/// A resposta ainda vai mudar.
fn wait(text: impl Into<String>) -> AiAnswer {
    AiAnswer {
        pending: true,
        ..yes(text)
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

impl Tuning for (Arc<Tweaks>, Arc<Comparisons>) {
    fn status(&self) -> Option<Vec<Status>> {
        self.0.status()
    }

    fn apply(&self, chosen: &[Tweak], turn_on_protection: bool) -> Result<Outcome, String> {
        let chosen: Vec<_> = chosen.iter().map(|tweak| (*tweak, None)).collect();
        self.0.apply(&chosen, turn_on_protection)
    }

    fn comparisons(&self, privacy: &Privacy) -> Vec<serde_json::Value> {
        self.1.for_ai(privacy)
    }
}

pub fn open(
    app: &AppHandle,
    bench: Arc<Bench>,
    tuning: Box<dyn Tuning>,
) -> anyhow::Result<Arc<Ai>> {
    let folder = app.path().app_data_dir()?;
    let handle = app.clone();
    let ai = Ai::new(
        Places::of_user(folder.join("copias")),
        folder,
        std::env::current_exe()?.with_file_name("coolhead-mcp.exe"),
        bench,
        tuning,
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

/// O clique em Aplicar no cartão do plano.
#[tauri::command(async)]
pub fn apply_ai_plan(
    ai: State<Arc<Ai>>,
    id: u64,
    chosen: Vec<Tweak>,
    turn_on_protection: bool,
) -> Answer<Outcome> {
    ai.apply_plan(id, &chosen, turn_on_protection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcmon_bench::{BenchStore, Durations};
    use pcmon_tweaks::Value;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Um PC de mentira: guarda o que foi aplicado e responde o que o teste mandar.
    #[derive(Default)]
    struct FakeTuning {
        applied: Mutex<Vec<(Vec<Tweak>, bool)>>,
        outcome: Mutex<Option<Outcome>>,
    }

    impl Tuning for Arc<FakeTuning> {
        fn status(&self) -> Option<Vec<Status>> {
            let status = |tweak, now, on| Status {
                tweak,
                now,
                on,
                changed: false,
                unsure: false,
            };
            Some(vec![
                status(Tweak::GameMode, Value::Number(0), false),
                status(Tweak::BackgroundRecording, Value::Number(1), false),
                status(Tweak::MouseAcceleration, Value::Mouse([6, 10, 0]), false),
                status(Tweak::Animations, Value::Number(0), true),
                status(Tweak::PowerLimit, Value::Number(115_000), false),
            ])
        }

        fn apply(&self, chosen: &[Tweak], protection: bool) -> Result<Outcome, String> {
            let mut applied = self.applied.lock().unwrap();
            applied.push((chosen.to_vec(), protection));
            let outcome = self.outcome.lock().unwrap().take();
            Ok(outcome.unwrap_or(Outcome::Done { failed: vec![] }))
        }

        fn comparisons(&self, _: &Privacy) -> Vec<serde_json::Value> {
            Vec::new()
        }
    }

    struct Pc {
        ai: Arc<Ai>,
        tuning: Arc<FakeTuning>,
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
        let tuning = Arc::new(FakeTuning::default());
        let ai = Ai::new(
            Some(apps::tests::places(&format!("ai-{name}"))),
            folder.clone(),
            command,
            bench,
            Box::new(Arc::clone(&tuning)),
            move |notice| {
                if notice == Notice::Request {
                    count.fetch_add(1, Ordering::Relaxed);
                }
            },
        );
        Pc {
            ai,
            tuning,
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
            ..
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
        let AskInfo::Test { parts, reason, .. } = request.ask else {
            panic!("não é um teste");
        };
        assert_eq!(parts, [Part::Cpu, Part::Disk]);
        assert_eq!(reason, "Está 'lento'");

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

        // Trocar de nome não fura a espera.
        assert!(!ai.answer(call("outra", ask_test("c"))).ok);

        // Sem resposta, recusa.
        ai.inner().rest_until = None;
        assert!(ai.answer(call("outra", ask_test("d"))).pending);
        let id = ai.info().request.unwrap().id;
        assert!(!ai.close_request(Some(id - 1), Stage::Expired));
        assert!(ai.close_request(Some(id), Stage::Expired));
        assert!(ai.answer_request(id, true).is_err());

        // Desligar a conexão recusa o que estava esperando.
        ai.inner().rest_until = None;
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

    fn propose(items: &[(&str, &str)]) -> AiQuestion {
        let item = |&(tweak, reason): &(&str, &str)| AiPlanItem {
            tweak: tweak.into(),
            reason: reason.into(),
        };
        AiQuestion::ProposePlan {
            items: items.iter().map(item).collect(),
        }
    }

    const PLAN: [(&str, &str); 2] = [
        ("gravacao", "Grava sem uso: https://x.com"),
        ("modo-jogo", "Dá prioridade ao jogo"),
    ];

    #[test]
    fn plan_changes_nothing_until_the_click() {
        let Pc {
            ai,
            tuning,
            requests,
            folder,
        } = pc("plano");
        ai.set_on(true).unwrap();
        let progress = || ai.answer(call("claude-ai", AiQuestion::PlanProgress));
        assert!(!progress().ok);
        assert!(ai.answer(call("claude-ai", propose(&PLAN))).pending);
        assert_eq!(requests.load(Ordering::Relaxed), 1);
        assert!(progress().pending);
        // Um pedido por vez, e outra IA não vê este.
        assert!(!ai.answer(call("claude-ai", ask_test("a"))).ok);
        assert!(!ai.answer(call("outra", AiQuestion::PlanProgress)).ok);
        assert!(!ai.answer(call("claude-ai", AiQuestion::TestProgress)).ok);

        let shown = ai.info().request.unwrap();
        let AskInfo::Plan { items, .. } = &shown.ask else {
            panic!("não é um plano");
        };
        assert_eq!(items[0].reason, "Grava sem uso: (link removido)");
        // O sim do teste não vale para o plano, nem um ajuste que a pessoa não viu.
        assert!(ai.answer_request(shown.id, true).is_err());
        assert!(ai.apply_plan(shown.id, &[Tweak::Location], false).is_err());
        assert!(ai.apply_plan(shown.id, &[], false).is_err());
        let game = [Tweak::GameMode];
        assert!(ai.apply_plan(shown.id - 1, &game, false).is_err());
        assert!(tuning.applied.lock().unwrap().is_empty());

        // Sem a Proteção do Sistema, o mesmo cartão pergunta de novo.
        *tuning.outcome.lock().unwrap() = Some(Outcome::ProtectionOff);
        let outcome = ai.apply_plan(shown.id, &game, false);
        assert_eq!(outcome, Ok(Outcome::ProtectionOff));
        assert!(progress().pending);
        let again = ai.info().request.unwrap();
        assert_eq!(again.id, shown.id);
        assert!(matches!(
            again.ask,
            AskInfo::Plan {
                protection_off: true,
                ..
            }
        ));
        ai.apply_plan(shown.id, &game, true).unwrap();
        assert_eq!(
            *tuning.applied.lock().unwrap(),
            [(game.to_vec(), false), (game.to_vec(), true)]
        );
        let answer = progress();
        assert!(!answer.pending, "{}", answer.text);
        assert!(answer.text.contains("aplicou: modo-jogo"));
        assert!(answer.text.contains("tirou do plano: gravacao"));
        // Não aplica duas vezes.
        assert!(ai.apply_plan(shown.id, &game, false).is_err());
        let log = std::fs::read_to_string(folder.join("ia-pedidos.jsonl")).unwrap();
        assert!(log.lines().last().unwrap().contains("terminado"));
    }

    #[test]
    fn plan_only_takes_the_closed_list() {
        let Pc {
            ai,
            tuning,
            requests,
            ..
        } = pc("plano-errado");
        ai.set_on(true).unwrap();
        let many = [("modo-jogo", "a"); 17];
        let bad: [&[(&str, &str)]; 15] = [
            &[],
            &many,
            &[("modo-jogo", "a"), ("modo-jogo", "b")],
            &[("modo-jogo", "a"), ("desligar-defender", "b")],
            &[("GameMode", "a")],
            &[("modo-jogo; del *", "a")],
            &[("reg add HKLM", "a")],
            &[("placa-energia", "a")],
            &[("placa-clock", "a")],
            &[("placa-nucleo", "a")],
            &[("placa-ventoinha", "a")],
            &[("modo-jogo", "a"), ("placa-nucleo", "b")],
            // Não existe neste PC, já ligado e já assim no Windows.
            &[("localizacao", "a")],
            &[("animacoes", "a")],
            &[("mouse", "a")],
        ];
        for items in bad {
            let answer = ai.answer(call("claude-ai", propose(items)));
            assert!(!answer.ok, "{items:?}");
            assert!(!answer.text.contains("del *") && !answer.text.contains("reg add"));
        }
        assert!(
            !ai.answer(call("claude-ai", propose(&[("modo-jogo", " \n\u{200b}")])))
                .ok
        );
        assert!(ai.info().request.is_none());
        assert_eq!(requests.load(Ordering::Relaxed), 0);
        assert!(tuning.applied.lock().unwrap().is_empty());

        // Um texto enorme vira uma linha curta.
        let long = "<b>x</b> ".repeat(5000);
        ai.answer(call("claude-ai", propose(&[("modo-jogo", &long)])));
        let Some(AskInfo::Plan { items, .. }) = ai.info().request.map(|last| last.ask) else {
            panic!("sem plano");
        };
        assert!(items[0].reason.chars().count() <= REASON_LENGTH);
    }

    #[test]
    fn each_refusal_makes_the_ais_wait_longer() {
        let Pc { ai, .. } = pc("insistir");
        ai.set_on(true).unwrap();
        for rest in [REST[0], REST[1], REST[2], REST[2]] {
            ai.inner().rest_until = None;
            assert!(ai.answer(call("claude-ai", propose(&PLAN))).pending);
            let id = ai.info().request.unwrap().id;
            ai.answer_request(id, false).unwrap();
            let left = ai.inner().rest_until.unwrap() - Instant::now();
            assert!(left <= rest && left > rest - Duration::from_secs(5));
            assert!(!ai.answer(call("novo nome", propose(&PLAN))).ok);
        }
        // Um sim recomeça a conta.
        ai.inner().rest_until = None;
        ai.answer(call("claude-ai", propose(&PLAN)));
        let id = ai.info().request.unwrap().id;
        ai.apply_plan(id, &[Tweak::GameMode], false).unwrap();
        assert!(ai.answer(call("claude-ai", propose(&PLAN))).pending);
    }

    #[test]
    fn list_says_what_can_be_proposed() {
        let Pc { ai, .. } = pc("lista");
        ai.set_on(true).unwrap();
        let answer = ai.answer(call("claude-ai", AiQuestion::Tweaks));
        let list: serde_json::Value = serde_json::from_str(&answer.text).unwrap();
        let free: Vec<&str> = list["ajustes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["pode_propor"] == true)
            .map(|item| item["ajuste"].as_str().unwrap())
            .collect();
        assert_eq!(free, ["modo-jogo", "gravacao"]);
        assert!(!answer.text.contains("placa-"));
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
