//! Tela Otimizações: lê, aplica e desfaz os ajustes da lista do `pcmon-tweaks`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pcmon_tweaks::card::{self, Card, Nvidia, Range};
use pcmon_tweaks::guard::{self, Signals};
use pcmon_tweaks::watch::{self, End};
use pcmon_tweaks::{Answer, Entry, Journal, Machine, Order, Outcome, Status, Tweak};
use pcmon_tweaks::{Value, WATCH_READY, system, user};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::permission::{self, Started};

pub const HELPER: &str = "coolhead-ajustes.exe";

/// Combinados com o vigia da placa. Valem enquanto o app estiver aberto.
fn signals() -> Option<&'static Signals> {
    static SIGNALS: OnceLock<Option<Signals>> = OnceLock::new();
    let create = || Signals::create(std::process::id()).ok();
    SIGNALS.get_or_init(create).as_ref()
}

/// Os ajustes vigiados que estão ligando e sendo testados agora.
static TESTING: Mutex<Vec<Tweak>> = Mutex::new(Vec::new());

fn testing() -> std::sync::MutexGuard<'static, Vec<Tweak>> {
    TESTING.lock().unwrap_or_else(|error| error.into_inner())
}

/// Desiste do teste em andamento. O vigia devolve a placa ao de fábrica e fecha.
fn stop_testing() {
    let testing = testing();
    if let Some(signals) = signals().filter(|_| !testing.is_empty()) {
        testing.iter().for_each(|tweak| signals.stop(*tweak));
    }
}

/// Quanto o vigia pode demorar para devolver a placa.
const RELEASE: Duration = Duration::from_secs(5);

/// A placa leva até um segundo para obedecer ao teto novo.
const CEILING_SETTLES: u64 = 10_000;

/// Este PC, com a placa em que dá para mexer.
pub struct Pc(Result<Nvidia, NoCard>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoCard {
    /// Sem placa NVIDIA, ou sem o driver dela.
    None,
    /// Mais de uma: não daria para saber qual a pessoa quer mudar.
    Many,
}

impl Pc {
    pub fn open() -> Self {
        Self(match Nvidia::open() {
            Some(gpu) if gpu.is_only() => Ok(gpu),
            Some(_) => Err(NoCard::Many),
            None => Err(NoCard::None),
        })
    }

    fn power(&self) -> Option<(u32, Range)> {
        let power = self.0.as_ref().ok()?.power().ok()?;
        Some((power.now, card::power_range(&power)?))
    }

    fn clock(&self) -> Option<Range> {
        card::clock_range(&self.0.as_ref().ok()?.clocks().ok()?)
    }

    /// O de agora e o que dá para escolher, no clock a mais ou na ventoinha.
    fn watched(&self, tweak: Tweak) -> Option<(Value, Range)> {
        if !WATCH_READY {
            return None;
        }
        let (offset, fan) = guard::read_card();
        if tweak == Tweak::FanSpeed {
            let fan = fan?;
            Some((fan_value(&fan), watch::fan_range(&fan)?))
        } else {
            let offset = offset?;
            Some((offset_value(offset.now), watch::offset_range(&offset)?))
        }
    }
}

impl Machine for Pc {
    fn read(&self, tweak: Tweak) -> anyhow::Result<Option<Value>> {
        Ok(match tweak {
            Tweak::PowerLimit => self.power().map(|(now, _)| Value::Number(now)),
            Tweak::ClockCeiling => self.clock().map(|_| {
                let ceiling = self.0.as_ref().ok().and_then(Card::ceiling);
                ceiling.map_or(Value::Missing, Value::Number)
            }),
            Tweak::ClockOffset | Tweak::FanSpeed => self.watched(tweak).map(|(now, _)| now),
            _ if tweak.needs_admin() => return system::read(tweak).map(Some),
            _ => return user::read(tweak),
        })
    }

    fn write(&mut self, tweak: Tweak, value: Value) -> anyhow::Result<()> {
        user::write(tweak, value)
    }

    fn elevate(&mut self, order: &Order) -> Answer {
        match order {
            Order::Apply {
                watch: Some(watch), ..
            } => {
                let wish = watch.wish;
                let offset = wish.offset.map(|_| Tweak::ClockOffset);
                let list = offset.into_iter().chain(wish.fan.map(|_| Tweak::FanSpeed));
                *testing() = list.collect();
                let answer = elevate_watched(order);
                testing().clear();
                answer
            }
            _ => elevate(order),
        }
    }

    fn release(&mut self, tweak: Tweak) -> bool {
        let Some(signals) = signals() else {
            return false;
        };
        signals.stop(tweak);
        let limit = Instant::now() + RELEASE;
        while Instant::now() < limit {
            if matches!(self.watched(tweak), Some((Value::Missing, _))) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn end(&self, tweak: Tweak, at: u64) -> Option<End> {
        if tweak.is_watched() {
            return guard::end_of(tweak, at);
        }
        let interrupted = guard::interrupted_since(at);
        if interrupted.is_some() || tweak != Tweak::ClockCeiling {
            return interrupted;
        }
        // Acima do teto, ele não está valendo: outro programa ou o driver o tirou.
        let gpu = self.0.as_ref().ok()?;
        let over = gpu.clock().ok()? > gpu.ceiling()? + 15;
        (over && now() > at + CEILING_SETTLES).then_some(End::Other)
    }
}

fn now() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| time.as_millis() as u64)
}

/// `Missing`: de fábrica.
fn offset_value(mhz: i32) -> Value {
    match mhz {
        0 => Value::Missing,
        _ => Value::Number(mhz.try_into().unwrap_or(0)),
    }
}

/// `Missing`: automática. Vale o que foi pedido à placa: a velocidade leva um tempo para chegar lá.
fn fan_value(fan: &watch::Fan) -> Value {
    let manual = fan.each.iter().find(|spin| spin.manual);
    manual.map_or(Value::Missing, |spin| {
        let target = spin.target.unwrap_or(spin.now);
        // Os nossos vão de 5 em 5. A placa pode ter arredondado.
        let ours = (target + 2) / 5 * 5;
        Value::Number(if spin.is_set_to(ours) { ours } else { target })
    })
}

/// O vigia continua aberto depois de ligar e testar: aí ele avisa, e o app segue. Se algo não der
/// certo, ele devolve a placa e fecha com o motivo.
fn elevate_watched(order: &Order) -> Answer {
    let Some(signals) = signals() else {
        return Answer::WatchFailed;
    };
    signals.clear(&testing());
    let watch = match permission::start_as_admin(HELPER, &order.to_args().join(" ")) {
        Ok(Started::Running(watch)) => watch,
        Ok(Started::Refused) => return Answer::Refused,
        Err(_) => return Answer::Crashed,
    };
    loop {
        match watch.wait(Duration::from_millis(100)) {
            Ok(Some(code)) => return Answer::from_code(code),
            Ok(None) if signals.is_ready() => return Answer::Done,
            Ok(None) => {}
            Err(_) => return Answer::Crashed,
        }
    }
}

/// Entrega o pedido ao `coolhead-ajustes` e espera.
pub fn elevate(order: &Order) -> Answer {
    match permission::run_as_admin(HELPER, &order.to_args().join(" ")) {
        Ok(Some(code)) => Answer::from_code(code),
        Ok(None) => Answer::Refused,
        Err(_) => Answer::Crashed,
    }
}

#[derive(Serialize)]
struct CardInfo {
    name: Option<String>,
    power: Option<Range>,
    clock: Option<Range>,
    offset: Option<Range>,
    fan: Option<Range>,
}

#[derive(Serialize)]
pub struct TweaksInfo {
    items: Vec<Status>,
    /// Do mais novo para o mais antigo.
    entries: Vec<Entry>,
    restore_point: Option<u64>,
    card: Option<CardInfo>,
    /// Por que não dá para mexer na placa.
    no_card: Option<NoCard>,
    /// Um ajuste ficou pela metade da última vez e foi resolvido ao abrir.
    recovered: bool,
}

/// Um ajuste ligado, para o recibo do teste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Changed {
    pub tweak: Tweak,
    pub before: Value,
    pub after: Value,
}

/// O registro fica aberto depois da primeira leitura. A trava faz um pedido esperar o outro.
pub struct Tweaks {
    path: PathBuf,
    open: Mutex<Option<(Journal, bool)>>,
}

/// Resolve logo ao abrir o app o que tiver ficado pela metade.
pub fn open(app: &AppHandle) -> tauri::Result<Arc<Tweaks>> {
    let tweaks = Arc::new(Tweaks {
        path: app.path().app_data_dir()?.join("ajustes.json"),
        open: Mutex::default(),
    });
    let first = Arc::clone(&tweaks);
    // Se falhar, a tela tenta de novo e mostra o erro.
    std::thread::spawn(move || first.with(|_, _, _| Ok(())));
    Ok(tweaks)
}

impl Tweaks {
    fn with<T>(
        &self,
        work: impl FnOnce(&mut Journal, &mut Pc, bool) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let mut open = self.open.lock().unwrap_or_else(|error| error.into_inner());
        let mut pc = Pc::open();
        if open.is_none() {
            *open = Some(Journal::open(self.path.clone(), &mut pc)?);
        }
        let (journal, recovered) = open.as_mut().expect("aberto acima");
        work(journal, &mut pc, *recovered)
    }

    /// Como cada ajuste está. `None`: mudando agora, ou o registro ainda não abriu.
    pub fn status(&self) -> Option<Vec<Status>> {
        // Uma leitura da tela passa logo. Uma mudança demora mais que isto.
        let limit = Instant::now() + Duration::from_secs(3);
        let mut open = loop {
            match self.open.try_lock() {
                Ok(open) => break open,
                Err(_) if Instant::now() < limit => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => return None,
            }
        };
        let (journal, _) = open.as_mut()?;
        journal.status(&Pc::open()).ok()
    }

    /// Se todos estão ligados ou todos desligados. `None`: misturados, ou mudando agora.
    pub fn all_on(&self, list: &[Tweak]) -> Option<bool> {
        let status = self.status()?;
        let mut states = status
            .iter()
            .filter(|status| list.contains(&status.tweak))
            .map(|status| (!status.changed).then_some(status.on));
        let first = states.next()??;
        states.all(|state| state == Some(first)).then_some(first)
    }

    /// O valor de antes e o de agora de cada ajuste ligado da lista. `None` se falta algum ou se
    /// um deles pode não valer mais.
    pub fn changed(&self, list: &[Tweak]) -> Option<Vec<Changed>> {
        let status = self.status()?;
        let sure = |tweak: &Tweak| {
            let mut status = status.iter();
            status.any(|s| s.tweak == *tweak && s.on && !s.changed && !s.unsure)
        };
        if !list.iter().all(sure) {
            return None;
        }
        let open = self.open.lock().unwrap_or_else(|error| error.into_inner());
        let (journal, _) = open.as_ref()?;
        list.iter()
            .map(|tweak| {
                // Do mais novo para o mais antigo: o primeiro é o que vale.
                let entry = journal.entries().find(|entry| entry.tweak == *tweak)?;
                Some(Changed {
                    tweak: *tweak,
                    before: entry.before,
                    after: entry.after,
                })
            })
            .collect()
    }

    /// A pessoa já confirmou na tela.
    pub fn apply(
        &self,
        chosen: &[(Tweak, Option<u32>)],
        turn_on_protection: bool,
    ) -> Result<Outcome, String> {
        self.with(|journal, pc, _| journal.apply(pc, chosen, turn_on_protection))
            .map_err(|e| format!("{e:#}"))
    }

    /// Ao fechar o app: desiste do teste da placa e espera um ajuste em andamento terminar e ficar
    /// no registro.
    pub fn finish(&self) {
        stop_testing();
        drop(self.open.lock());
    }
}

async fn run<T: Send + 'static>(
    tweaks: State<'_, Arc<Tweaks>>,
    work: impl FnOnce(&mut Journal, &mut Pc, bool) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    let tweaks = Arc::clone(&tweaks);
    tauri::async_runtime::spawn_blocking(move || tweaks.with(work))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn tweaks_info(tweaks: State<'_, Arc<Tweaks>>) -> Result<TweaksInfo, String> {
    run(tweaks, |journal, pc, recovered| {
        let items = journal.status(pc)?;
        Ok(TweaksInfo {
            items,
            entries: journal.entries().cloned().collect(),
            restore_point: journal.restore_point(),
            card: pc.0.as_ref().ok().map(|gpu| CardInfo {
                name: gpu.name(),
                power: pc.power().map(|(_, range)| range),
                clock: pc.clock(),
                offset: pc.watched(Tweak::ClockOffset).map(|(_, range)| range),
                fan: pc.watched(Tweak::FanSpeed).map(|(_, range)| range),
            }),
            no_card: pc.0.as_ref().err().copied(),
            recovered,
        })
    })
    .await
}

/// A pessoa já confirmou na tela.
#[tauri::command]
pub async fn apply_tweaks(
    tweaks: State<'_, Arc<Tweaks>>,
    chosen: Vec<(Tweak, Option<u32>)>,
    turn_on_protection: bool,
) -> Result<Outcome, String> {
    run(tweaks, move |journal, pc, _| {
        journal.apply(pc, &chosen, turn_on_protection)
    })
    .await
}

#[tauri::command]
pub async fn undo_tweaks(
    tweaks: State<'_, Arc<Tweaks>>,
    list: Vec<Tweak>,
    force: bool,
) -> Result<Outcome, String> {
    run(tweaks, move |journal, pc, _| journal.undo(pc, &list, force)).await
}

/// Não espera a vez: quem segura a trava é o próprio teste.
#[tauri::command]
pub fn stop_card_test() {
    stop_testing();
}

#[tauri::command]
pub async fn open_restore() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(permission::open_system_restore)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_values_are_not_a_choice() {
        let fan = |manual: [bool; 2], target| {
            let each = manual.map(|manual| watch::Spin {
                now: 33,
                target: Some(target),
                manual,
            });
            fan_value(&watch::Fan {
                each: each.into(),
                min: 30,
                max: 100,
            })
        };
        assert_eq!(fan([false; 2], 30), Value::Missing);
        // Enquanto acelera, já mostra a velocidade pedida.
        assert_eq!(fan([true; 2], 60), Value::Number(60));
        assert_eq!(fan([true; 2], 59), Value::Number(60));
        assert_eq!(fan([false, true], 62), Value::Number(62));
        assert_eq!(offset_value(0), Value::Missing);
        assert_eq!(offset_value(45), Value::Number(45));
        // Menos clock foi outro programa: não é o de fábrica.
        assert_eq!(offset_value(-50), Value::Number(0));
    }

    #[test]
    fn stopping_without_a_test_asks_for_nothing() {
        stop_testing();
        assert!(!signals().unwrap().is_ready());
    }
}
