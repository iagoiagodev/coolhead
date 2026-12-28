//! Tela Otimizações: lê, aplica e desfaz os ajustes da lista do `pcmon-tweaks`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pcmon_tweaks::card::{self, Card, Nvidia, Range};
use pcmon_tweaks::{Answer, CARD_READY, Entry, Journal, Machine, Order, Outcome, Status, Tweak};
use pcmon_tweaks::{Value, system, user};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::permission;

pub const HELPER: &str = "coolhead-ajustes.exe";

/// Este PC.
pub struct Pc(Option<Nvidia>);

impl Pc {
    pub fn open() -> Self {
        Self(if CARD_READY { Nvidia::open() } else { None })
    }

    fn power(&self) -> Option<(u32, Range)> {
        let power = self.0.as_ref()?.power().ok()?;
        Some((power.now, card::power_range(&power)?))
    }

    fn clock(&self) -> Option<Range> {
        card::clock_range(&self.0.as_ref()?.clocks().ok()?)
    }
}

impl Machine for Pc {
    fn read(&self, tweak: Tweak) -> anyhow::Result<Option<Value>> {
        Ok(match tweak {
            Tweak::PowerLimit => self.power().map(|(now, _)| Value::Number(now)),
            Tweak::ClockCeiling => self.clock().map(|_| {
                let ceiling = self.0.as_ref().and_then(Card::ceiling);
                ceiling.map_or(Value::Missing, Value::Number)
            }),
            _ if tweak.needs_admin() => return system::read(tweak).map(Some),
            _ => return user::read(tweak),
        })
    }

    fn write(&mut self, tweak: Tweak, value: Value) -> anyhow::Result<()> {
        user::write(tweak, value)
    }

    fn elevate(&mut self, order: &Order) -> Answer {
        elevate(order)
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
}

#[derive(Serialize)]
pub struct TweaksInfo {
    items: Vec<Status>,
    /// Do mais novo para o mais antigo.
    entries: Vec<Entry>,
    restore_point: Option<u64>,
    card: Option<CardInfo>,
    /// Um ajuste ficou pela metade da última vez e foi resolvido ao abrir.
    recovered: bool,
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

    /// A pessoa já confirmou na tela.
    pub fn apply(
        &self,
        chosen: &[(Tweak, Option<u32>)],
        turn_on_protection: bool,
    ) -> Result<Outcome, String> {
        self.with(|journal, pc, _| journal.apply(pc, chosen, turn_on_protection))
            .map_err(|e| format!("{e:#}"))
    }

    /// Ao fechar o app: espera um ajuste em andamento terminar e ficar no registro.
    pub fn finish(&self) {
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
            card: pc.0.as_ref().map(|gpu| CardInfo {
                name: gpu.name(),
                power: pc.power().map(|(_, range)| range),
                clock: pc.clock(),
            }),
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

#[tauri::command]
pub async fn open_restore() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(permission::open_system_restore)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
