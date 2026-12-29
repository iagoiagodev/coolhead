//! Testar antes e depois: três gravações de 1 minuto de cada jeito, no mesmo jogo.
//!
//! O lado de cada gravação é o que estava valendo no PC quando ela começou e quando terminou.
//! Quem diz se há diferença é a tela, com a regra de `app/src/comparison.ts`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use pcmon_core::{Game, PcSetup, Session, SessionEnd, SessionStats, load_settings, save_settings};
use pcmon_tweaks::Tweak;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::State;

use crate::ai::answers::Privacy;
use crate::game_mode::{Did, GameMode};
use crate::sessions::now_ms;
use crate::tweaks::{Changed, Tweaks};

pub const TEST_S: f64 = 60.0;
const PER_SIDE: usize = 3;
const KEPT: usize = 30;
/// Depois disso, o jogo, o driver e o PC já podem ser outros.
const LONGEST_MS: u64 = 24 * 60 * 60 * 1_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "tweaks", rename_all = "kebab-case")]
pub enum Subject {
    GameMode,
    Tweaks(Vec<Tweak>),
}

/// O que a comparação usa de cada gravação.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Measure {
    average_fps: f64,
    low_1pct_fps: Option<f64>,
    low_01pct_fps: Option<f64>,
    gpu_celsius: Option<f64>,
    /// Faltam nos testes de antes da 0.15.
    #[serde(default)]
    gpu_watts: Option<f64>,
    #[serde(default)]
    gpu_usage: Option<f64>,
}

/// O que estava mudado nos testes "com". Vai para o recibo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "list", rename_all = "kebab-case")]
pub enum What {
    GameMode(Did),
    Tweaks(Vec<Changed>),
}

impl From<&SessionStats> for Measure {
    fn from(stats: &SessionStats) -> Self {
        Self {
            average_fps: stats.average_fps,
            low_1pct_fps: stats.low_1pct_fps,
            low_01pct_fps: stats.low_01pct_fps,
            gpu_celsius: stats.gpu_temperature_c.map(|range| range.average),
            gpu_watts: stats.gpu_power_w.map(|range| range.average),
            gpu_usage: stats.gpu_usage_pct.map(|range| range.average),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Test {
    /// Quando começou, em ms.
    id: u64,
    subject: Subject,
    game: Game,
    /// O lado que é gravado primeiro: `true` é com o ajuste.
    with_first: bool,
    without: Vec<Measure>,
    with: Vec<Measure>,
    pc: Option<PcSetup>,
    #[serde(default)]
    what: Option<What>,
}

impl Test {
    fn side(&mut self, with: bool) -> &mut Vec<Measure> {
        if with {
            &mut self.with
        } else {
            &mut self.without
        }
    }

    /// A mesma regra da tela: só há diferença se todos os testes de um lado ficam acima ou abaixo
    /// de todos os do outro.
    fn for_ai(&self, privacy: &Privacy) -> Value {
        let average = |list: &[Measure]| list.iter().map(|m| m.average_fps.round()).collect();
        let (without, with): (Vec<f64>, Vec<f64>) = (average(&self.without), average(&self.with));
        let exact = |list: &[Measure], pick: fn(f64, f64) -> f64| {
            list.iter().map(|m| m.average_fps).reduce(pick)
        };
        let above = exact(&self.with, f64::min) > exact(&self.without, f64::max);
        let below = exact(&self.with, f64::max) < exact(&self.without, f64::min);
        json!({
            "o_que": match &self.subject {
                Subject::GameMode => json!("modo-jogo-do-coolhead"),
                Subject::Tweaks(list) => json!(list),
            },
            "jogo": privacy.safe(&self.game.name),
            "fps_medio_sem": without,
            "fps_medio_com": with,
            "resultado": match (above, below) {
                (true, _) => "mais FPS com o ajuste",
                (_, true) => "menos FPS com o ajuste",
                _ => "sem diferença",
            },
        })
    }

    fn is_done(&self) -> bool {
        self.with.len() >= PER_SIDE && self.without.len() >= PER_SIDE
    }

    /// O lado que falta gravar agora.
    fn next(&self) -> bool {
        let first = if self.with_first {
            &self.with
        } else {
            &self.without
        };
        if first.len() < PER_SIDE {
            self.with_first
        } else {
            !self.with_first
        }
    }

    fn add(
        &mut self,
        session: &Session,
        side: Option<bool>,
        what: Option<What>,
    ) -> Result<(), &'static str> {
        let summary = &session.summary;
        if summary.end != SessionEnd::TimeLimit {
            return Err("O teste parou antes de 1 minuto e não contou.");
        }
        let Some(side) = side else {
            return Err("Algo mudou no meio do teste, e ele não contou.");
        };
        if side != self.next() {
            return Err("O ajuste não estava do jeito que este teste pede, e ele não contou.");
        }
        if self.pc.as_ref().is_some_and(|pc| *pc != summary.pc) {
            return Err("O PC ou o driver mudou desde o primeiro teste. Comece de novo.");
        }
        if side && what.is_none() && matches!(self.subject, Subject::Tweaks(_)) {
            return Err(
                "O Coolhead não tem certeza de que o ajuste ainda vale. Desfaça e aplique de novo.",
            );
        }
        // Com 90 W num teste e 100 W no outro, a média não diria nada.
        if side
            && let Some(What::Tweaks(first)) = &self.what
            && what != Some(What::Tweaks(first.clone()))
        {
            return Err("O valor do ajuste mudou desde o primeiro teste com ele. Comece de novo.");
        }
        match (&mut self.what, what) {
            _ if !side => {}
            (Some(What::GameMode(did)), Some(What::GameMode(more))) => did.join(more),
            (_, None) => {}
            (now, what) => *now = what,
        }
        self.pc.get_or_insert_with(|| summary.pc.clone());
        self.side(side).push(Measure::from(&summary.stats));
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    open: Option<Test>,
    /// Do mais novo para o mais antigo.
    done: Vec<Test>,
}

struct Shared {
    saved: Saved,
    note: Option<String>,
}

pub struct Comparisons {
    file: PathBuf,
    shared: Mutex<Shared>,
    mode: Arc<GameMode>,
    tweaks: Arc<Tweaks>,
}

pub fn open(folder: &Path, mode: Arc<GameMode>, tweaks: Arc<Tweaks>) -> Arc<Comparisons> {
    let file = folder.join("comparacao.json");
    let mut saved: Saved = load_settings(&file).unwrap_or_default();
    let old = |test: &mut Test| now_ms().saturating_sub(test.id) > LONGEST_MS;
    saved.open.take_if(old);
    let comparisons = Comparisons {
        file,
        shared: Mutex::new(Shared { saved, note: None }),
        mode,
        tweaks,
    };
    comparisons.guide(&comparisons.lock());
    Arc::new(comparisons)
}

impl Comparisons {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Põe o Modo Jogo no lado que o teste pede. Sem teste, valem as escolhas da pessoa.
    fn guide(&self, shared: &Shared) {
        let test = shared.saved.open.as_ref();
        let test = test.filter(|test| test.subject == Subject::GameMode);
        let order = test.and_then(|test| Some((test.game.path.clone()?, test.next())));
        self.mode.set_test(order);
    }

    /// Há um teste esperando uma gravação deste jogo.
    pub fn waits_for(&self, game: &Game) -> bool {
        let shared = self.lock();
        let open = shared.saved.open.as_ref();
        open.is_some_and(|test| test.game.is_same(game))
    }

    /// Os testes prontos, do mais novo para o mais antigo, para uma IA ler.
    pub fn for_ai(&self, privacy: &Privacy) -> Vec<Value> {
        let done = &self.lock().saved.done;
        done.iter().map(|test| test.for_ai(privacy)).collect()
    }

    /// O que vale no PC agora: com, sem ou, no meio de uma mudança, nada.
    pub fn side(&self) -> Option<bool> {
        let test = self.lock().saved.open.clone()?;
        match &test.subject {
            Subject::GameMode => self.mode.is_on(test.game.path.as_deref()?),
            Subject::Tweaks(list) => self.tweaks.all_on(list),
        }
    }

    /// O que está mudado agora, para o recibo.
    fn what(&self) -> Option<What> {
        let subject = self.lock().saved.open.as_ref()?.subject.clone();
        match subject {
            Subject::GameMode => self.mode.did().map(What::GameMode),
            Subject::Tweaks(list) => self.tweaks.changed(&list).map(What::Tweaks),
        }
    }

    /// `started_on` é o lado de quando a gravação começou.
    /// Devolve o recado para mostrar em cima do jogo.
    pub fn add(&self, session: &Session, started_on: Option<bool>) -> Option<String> {
        if !self.waits_for(&session.summary.game) {
            return None;
        }
        let side = self.side().filter(|side| Some(*side) == started_on);
        let what = self.what().filter(|_| side == Some(true));
        let mut shared = self.lock();
        let test = shared.saved.open.as_mut()?;
        let added = test.add(session, side, what);
        let done = test.is_done();
        let told = match added {
            Err(_) => "Este teste não contou: veja o Coolhead".into(),
            Ok(()) if done => "Teste pronto: veja o Coolhead".into(),
            Ok(()) => format!("Teste {} de 6 pronto", test.with.len() + test.without.len()),
        };
        shared.note = added.err().map(str::to_owned);
        if done && let Some(test) = shared.saved.open.take() {
            let list = &mut shared.saved.done;
            list.retain(|old| old.subject != test.subject || !old.game.is_same(&test.game));
            list.insert(0, test);
            list.truncate(KEPT);
        }
        self.guide(&shared);
        if let Err(error) = save_settings(&self.file, &shared.saved) {
            shared.note = Some(format!("O teste não foi salvo no disco: {error:#}"));
        }
        Some(told)
    }
}

#[derive(Serialize)]
pub struct Info {
    open: Option<Test>,
    /// O lado que falta gravar e o que vale agora.
    next: Option<bool>,
    now: Option<bool>,
    done: Vec<Test>,
    note: Option<String>,
}

type Shown<'a> = State<'a, Arc<Comparisons>>;

#[tauri::command(async)]
pub fn comparison_info(comparisons: Shown<'_>) -> Info {
    let now = comparisons.side();
    let shared = comparisons.lock();
    let open = shared.saved.open.clone();
    Info {
        next: open.as_ref().map(Test::next),
        open,
        now,
        done: shared.saved.done.clone(),
        note: shared.note.clone(),
    }
}

/// Um teste por vez: começar outro descarta o que estava pela metade. Devolve o número dele.
#[tauri::command(async)]
pub fn start_comparison(
    comparisons: Shown<'_>,
    subject: Subject,
    path: PathBuf,
    name: String,
) -> Result<u64, String> {
    let with_first = match &subject {
        Subject::GameMode => false,
        Subject::Tweaks(list) => comparisons
            .tweaks
            .all_on(list)
            .ok_or("Os ajustes precisam estar todos ligados ou todos desligados.")?,
    };
    let mut shared = comparisons.lock();
    let id = now_ms();
    shared.note = None;
    shared.saved.open = Some(Test {
        id,
        subject,
        game: Game {
            name,
            path: Some(path),
        },
        with_first,
        without: Vec::new(),
        with: Vec::new(),
        pc: None,
        what: None,
    });
    comparisons.guide(&shared);
    save_settings(&comparisons.file, &shared.saved).map_err(|e| format!("{e:#}"))?;
    Ok(id)
}

/// Desiste do teste aberto. Os prontos continuam.
#[tauri::command(async)]
pub fn cancel_comparison(comparisons: Shown<'_>) -> Result<(), String> {
    let mut shared = comparisons.lock();
    shared.note = None;
    shared.saved.open = None;
    comparisons.guide(&shared);
    save_settings(&comparisons.file, &shared.saved).map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(end: &str, gpu: &str) -> Session {
        serde_json::from_value(serde_json::json!({
            "id": 1, "game": {"name": "Jogo", "path": "C:\\jogo.exe"},
            "pc": {"os": null, "cpu": null, "gpu": gpu, "gpu_driver": null,
                   "memory_bytes": null, "memory_speed": null},
            "note": "", "duration_s": 60.0, "end": end,
            "stats": {"frames": 6000, "average_fps": 100.0, "low_1pct_fps": 80.0,
                      "low_01pct_fps": null, "cpu_usage_pct": null, "cpu_temperature_c": null,
                      "cpu_clock_mhz": null, "gpu_usage_pct": null, "gpu_temperature_c": null,
                      "gpu_clock_mhz": null},
            "frame_at_s": [], "frame_ms": [], "readings": [], "marks_s": []
        }))
        .unwrap()
    }

    #[test]
    fn three_on_each_side_and_only_the_side_that_is_missing() {
        let whole = session("time_limit", "A");
        let mut test = Test {
            id: 1,
            subject: Subject::GameMode,
            game: whole.summary.game.clone(),
            with_first: false,
            without: Vec::new(),
            with: Vec::new(),
            pc: None,
            what: None,
        };
        assert!(
            test.add(&session("stopped", "A"), Some(false), None)
                .is_err()
        );
        assert!(test.add(&whole, None, None).is_err());
        assert!(test.add(&whole, Some(true), None).is_err());
        for _ in 0..PER_SIDE {
            assert!(!test.next());
            test.add(&whole, Some(false), None).unwrap();
        }
        assert!(test.next() && !test.is_done());
        // Outra placa no meio não vale.
        assert!(
            test.add(&session("time_limit", "B"), Some(true), None)
                .is_err()
        );
        for _ in 0..PER_SIDE {
            test.add(&whole, Some(true), None).unwrap();
        }
        assert!(test.is_done());
        assert_eq!((test.without.len(), test.with.len()), (3, 3));
    }

    #[test]
    fn the_receipt_keeps_the_value_and_refuses_another_one() {
        let whole = session("time_limit", "A");
        let mut test: Test = serde_json::from_value(json!({
            "id": 1, "subject": {"kind": "tweaks", "tweaks": ["placa-energia"]},
            "game": {"name": "Jogo", "path": null}, "with_first": true,
            "without": [], "with": [], "pc": null
        }))
        .unwrap();
        let watts = |after| {
            Some(What::Tweaks(vec![Changed {
                tweak: Tweak::PowerLimit,
                before: pcmon_tweaks::Value::Number(115_000),
                after: pcmon_tweaks::Value::Number(after),
            }]))
        };
        test.add(&whole, Some(true), watts(100_000)).unwrap();
        assert!(test.add(&whole, Some(true), watts(95_000)).is_err());
        assert!(test.add(&whole, Some(true), None).is_err());
        assert_eq!(test.with.len(), 1);
        test.add(&whole, Some(true), watts(100_000)).unwrap();
        test.add(&whole, Some(true), watts(100_000)).unwrap();
        test.add(&whole, Some(false), None).unwrap();
        assert_eq!(test.what, watts(100_000));
        let saved = serde_json::to_string(&test).unwrap();
        assert_eq!(
            serde_json::from_str::<Test>(&saved).unwrap().what,
            test.what
        );
    }

    #[test]
    fn a_test_from_before_the_receipt_still_opens() {
        let old = json!({"average_fps": 100.0, "low_1pct_fps": null, "low_01pct_fps": null,
                         "gpu_celsius": 60.0});
        let old: Measure = serde_json::from_value(old).unwrap();
        assert_eq!((old.gpu_watts, old.gpu_usage), (None, None));
    }

    #[test]
    fn ai_reads_the_same_verdict_and_no_path() {
        let measures = |list: [f64; 3]| {
            let fps = |average_fps| Measure {
                average_fps,
                low_1pct_fps: None,
                low_01pct_fps: None,
                gpu_celsius: None,
                gpu_watts: None,
                gpu_usage: None,
            };
            list.map(fps).to_vec()
        };
        let mut test = Test {
            id: 1,
            subject: Subject::Tweaks(vec![Tweak::WindowedGames]),
            game: session("time_limit", "A").summary.game,
            with_first: false,
            without: measures([100.0, 101.0, 102.0]),
            with: measures([110.0, 111.0, 112.0]),
            pc: None,
            what: None,
        };
        let privacy = Privacy::of_user();
        let seen = test.for_ai(&privacy);
        assert_eq!(seen["resultado"], "mais FPS com o ajuste");
        assert_eq!(seen["o_que"], json!(["janela"]));
        assert!(!seen.to_string().contains("jogo.exe"));
        std::mem::swap(&mut test.with, &mut test.without);
        assert_eq!(test.for_ai(&privacy)["resultado"], "menos FPS com o ajuste");
        test.with = measures([101.5, 120.0, 130.0]);
        test.without = measures([100.0, 101.0, 102.0]);
        assert_eq!(test.for_ai(&privacy)["resultado"], "sem diferença");
    }
}
