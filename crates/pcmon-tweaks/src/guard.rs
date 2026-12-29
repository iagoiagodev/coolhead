//! O vigia de verdade: a placa pela NVML, o app pelo processo dele, a pessoa por sinais do
//! Windows e as falhas do driver pelo registro de eventos.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use nvml_wrapper::enum_wrappers::device::{
    Clock, PerformanceState, TemperatureSensor, TemperatureThreshold,
};
use nvml_wrapper::enums::device::FanControlPolicy;
use nvml_wrapper::{Device, Nvml};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::EventLog::{
    EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateEventW, EVENT_MODIFY_STATE, OpenEventW, OpenProcess,
    PROCESS_SYNCHRONIZE, ResetEvent, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
    SetProcessShutdownParameters, WaitForSingleObject,
};
use windows::Win32::System::WindowsProgramming::{QueryInterruptTime, QueryUnbiasedInterruptTime};
use windows::core::{HSTRING, w};
use windows_registry::LOCAL_MACHINE;

use crate::watch::{End, Fan, Heat, Offset, Post, Spin, Tick};
use crate::{Answer, Tweak};

/// Entre uma olhada e outra.
const LOOK: Duration = Duration::from_millis(500);
/// Entre uma busca e outra no registro de eventos.
const LOG: Duration = Duration::from_secs(2);
/// Além do tempo do teste, para abrir e comparar as imagens. Depois disso, a placa travou.
const TEST_SLACK: Duration = Duration::from_secs(30);
/// Menos que isto é só diferença entre os dois relógios.
const ASLEEP: Duration = Duration::from_secs(1);

pub const TEST: &str = "provar";
const NVIDIA: u32 = 0x10DE;

/// Combinados entre o app e o vigia. Quem cria é o app; sem eles, o vigia não começa.
pub struct Signals {
    /// O vigia ligou e testou tudo, e agora só toma conta.
    ready: OwnedHandle,
    /// A pessoa pediu para parar cada um.
    offset: OwnedHandle,
    fan: OwnedHandle,
}

impl Signals {
    pub fn create(app: u32) -> Result<Self> {
        Self::each(|name| {
            let name = signal_name(app, name);
            // SAFETY: o nome vive durante a chamada e o handle é novo e só nosso.
            Ok(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &name)?.0) })
        })
    }

    fn open(app: u32) -> Result<Self> {
        Self::each(|name| {
            let name = signal_name(app, name);
            let access = EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE;
            // SAFETY: o nome vive durante a chamada e o handle é novo e só nosso.
            Ok(unsafe { OwnedHandle::from_raw_handle(OpenEventW(access, false, &name)?.0) })
        })
    }

    fn each(make: impl Fn(&str) -> Result<OwnedHandle>) -> Result<Self> {
        Ok(Self {
            ready: make("pronto")?,
            offset: make("nucleo")?,
            fan: make("ventoinha")?,
        })
    }

    fn of(&self, tweak: Tweak) -> Option<&OwnedHandle> {
        match tweak {
            Tweak::ClockOffset => Some(&self.offset),
            Tweak::FanSpeed => Some(&self.fan),
            _ => None,
        }
    }

    /// Antes de abrir o vigia: um pedido antigo não vale para ele.
    pub fn clear(&self, tweaks: &[Tweak]) {
        let stops = tweaks.iter().filter_map(|tweak| self.of(*tweak));
        for event in stops.chain([&self.ready]) {
            // SAFETY: o evento está aberto.
            let _ = unsafe { ResetEvent(HANDLE(event.as_raw_handle())) };
        }
    }

    pub fn stop(&self, tweak: Tweak) {
        if let Some(event) = self.of(tweak) {
            set(event);
        }
    }

    pub fn is_ready(&self) -> bool {
        is_set(&self.ready)
    }

    fn stopped(&self, tweak: Tweak) -> bool {
        self.of(tweak).is_some_and(is_set)
    }
}

fn signal_name(app: u32, name: &str) -> HSTRING {
    HSTRING::from(format!(r"Local\coolhead-placa-{app}-{name}"))
}

fn set(event: &OwnedHandle) {
    // SAFETY: o evento está aberto.
    let _ = unsafe { SetEvent(HANDLE(event.as_raw_handle())) };
}

fn is_set(event: &OwnedHandle) -> bool {
    // SAFETY: o evento está aberto.
    unsafe { WaitForSingleObject(HANDLE(event.as_raw_handle()), 0) == WAIT_OBJECT_0 }
}

/// Chave que o Windows apaga sozinho quando o PC reinicia, junto com o que está na placa.
const NOTE_KEY: &str = r"SOFTWARE\CoolheadPlacaVigia";

fn note_name(tweak: Tweak) -> &'static str {
    if tweak == Tweak::FanSpeed {
        "Ventoinha"
    } else {
        "Nucleo"
    }
}

/// O que o vigia anotou. `Err`: não há anotação. `Ok(None)`: ainda vale.
fn read_note(tweak: Tweak) -> Result<Option<End>> {
    let code = LOCAL_MACHINE.open(NOTE_KEY)?.get_u32(note_name(tweak))?;
    Ok(End::from_code(code))
}

/// Por que um ajuste ligado em `at` (milissegundos desde 1970) acabou. `None`: ainda vale, ou não
/// dá para saber.
pub fn end_of(tweak: Tweak, at: u64) -> Option<End> {
    read_note(tweak).unwrap_or_else(|_| {
        // Com um segundo de folga entre os dois relógios.
        (at + 1000 < started_at()).then_some(End::Restarted)
    })
}

/// O que pode ter derrubado um ajuste da placa ligado em `at` e que ninguém vigia. Com a
/// inicialização rápida, Desligar não conta como ligar de novo, mas o Windows registra.
pub fn interrupted_since(at: u64) -> Option<End> {
    let boot = "Provider[@Name='Microsoft-Windows-Kernel-Boot'] and EventID=27";
    let sleep = "Provider[@Name='Microsoft-Windows-Kernel-Power'] and EventID=42";
    let time = crate::journal::now().saturating_sub(at);
    let logged = |event: &str| {
        let query = format!("*[System[{event} and TimeCreated[timediff(@SystemTime) <= {time}]]]");
        any_event(&HSTRING::from(query)).unwrap_or(false)
    };
    if at + 1000 < started_at() || logged(boot) {
        Some(End::Restarted)
    } else {
        logged(sleep).then_some(End::Slept)
    }
}

/// Quando o Windows ligou, em milissegundos desde 1970.
fn started_at() -> u64 {
    // SAFETY: sem ponteiros.
    crate::journal::now().saturating_sub(unsafe { QueryInterruptTime() } / 10_000)
}

/// Só lê a placa. `None` sem placa NVIDIA, ou com mais de uma: não daria para saber qual é.
fn only_card(nvml: &Nvml) -> Option<Device<'_>> {
    (nvml.device_count().ok()? == 1).then(|| nvml.device_by_index(0).ok())?
}

/// O clock a mais e a ventoinha de agora. O que a placa não tem vem `None`.
pub fn read_card() -> (Option<Offset>, Option<Fan>) {
    let Ok(nvml) = Nvml::init() else {
        return (None, None);
    };
    let Some(device) = only_card(&nvml) else {
        return (None, None);
    };
    (read_offset(&device).ok(), read_fan(&device).ok())
}

fn read_offset(device: &Device<'_>) -> Result<Offset> {
    let offset = device.clock_offset(Clock::Graphics, PerformanceState::Zero)?;
    Ok(Offset {
        now: offset.clock_offset_mhz,
        min: offset.min_clock_offset_mhz,
        max: offset.max_clock_offset_mhz,
    })
}

fn read_fan(device: &Device<'_>) -> Result<Fan> {
    let count = device.num_fans()?;
    ensure!(count > 0, "a placa não tem ventoinha");
    let (min, max) = device.min_max_fan_speed()?;
    let spin = |fan| {
        Ok(Spin {
            now: device.fan_speed(fan)?,
            target: target_speed(device, fan),
            manual: device.fan_control_policy(fan)? == FanControlPolicy::Manual,
        })
    };
    let each = (0..count).map(spin).collect::<Result<_>>()?;
    Ok(Fan { each, min, max })
}

/// O `nvml-wrapper` ainda não tem esta leitura. `None`: o driver ou a placa não informam.
fn target_speed(device: &Device<'_>, fan: u32) -> Option<u32> {
    let lib = device.nvml().lib();
    let read = lib.nvmlDeviceGetTargetFanSpeed.as_ref().ok()?;
    let mut percent = 0;
    // SAFETY: a placa e a biblioteca vivem mais que a chamada, que só escreve em `percent`.
    let code = unsafe { read(device.handle(), fan, &mut percent) };
    // Zero é NVML_SUCCESS.
    (code == 0).then_some(percent)
}

fn read_heat(device: &Device<'_>) -> Result<Heat> {
    let limit = [
        TemperatureThreshold::AcousticCurr,
        TemperatureThreshold::GpuMax,
    ]
    .into_iter()
    .filter_map(|limit| device.temperature_threshold(limit).ok())
    .filter(|celsius| *celsius > 0)
    .min();
    Ok(Heat {
        now: device.temperature(TemperatureSensor::Gpu)?,
        limit: limit.context("a placa não diz o limite de temperatura")?,
    })
}

/// O teste, em outro processo: se a placa travar, ele cai ou é fechado, e o vigia continua.
struct Test {
    process: Child,
    limit: Instant,
}

pub struct Guard {
    nvml: Nvml,
    app: OwnedHandle,
    signals: Signals,
    test: Option<Test>,
    start: Instant,
    last_log: Instant,
    /// Quanto tempo o PC já dormiu desde que ligou.
    asleep: Duration,
}

impl Guard {
    /// Abre tudo de que precisa para tomar conta, sem mexer na placa.
    pub fn open(app: u32) -> Result<Self> {
        let signals = Signals::open(app)?;
        // Sem o registro de eventos, uma falha do driver passaria em branco.
        failed_since(Duration::ZERO)?;
        // Ao desligar o PC, o Windows fecha este programa depois do app.
        // SAFETY: sem ponteiros.
        unsafe { SetProcessShutdownParameters(0x100, 0)? };
        Self::with(app, signals)
    }

    /// Só para devolver o que ficou na placa sem ninguém tomando conta.
    pub fn alone() -> Result<Self> {
        let this = std::process::id();
        Self::with(this, Signals::create(this)?)
    }

    fn with(app: u32, signals: Signals) -> Result<Self> {
        // SAFETY: o handle é novo e só nosso.
        let app_process = unsafe {
            OwnedHandle::from_raw_handle(OpenProcess(PROCESS_SYNCHRONIZE, false, app)?.0)
        };
        let nvml = Nvml::init()?;
        only_card(&nvml).context("precisa de uma placa NVIDIA só")?;
        Ok(Self {
            nvml,
            app: app_process,
            signals,
            test: None,
            start: Instant::now(),
            last_log: Instant::now(),
            asleep: asleep(),
        })
    }

    fn device(&self) -> Result<Device<'_>> {
        only_card(&self.nvml).context("a placa sumiu")
    }
}

impl Post for Guard {
    fn offset(&self) -> Result<Offset> {
        read_offset(&self.device()?)
    }

    fn set_offset(&mut self, mhz: u32) -> Result<()> {
        let mhz = mhz.try_into()?;
        let mut device = self.device()?;
        Ok(device.set_clock_offset(Clock::Graphics, PerformanceState::Zero, mhz)?)
    }

    fn fan(&self) -> Result<Fan> {
        read_fan(&self.device()?)
    }

    fn set_fan(&mut self, percent: u32) -> Result<()> {
        let mut device = self.device()?;
        for fan in 0..device.num_fans()? {
            device.set_fan_speed(fan, percent)?;
        }
        Ok(())
    }

    fn free_fan(&mut self, index: u32) -> Result<()> {
        Ok(self.device()?.set_default_fan_speed(index)?)
    }

    fn heat(&self) -> Result<Heat> {
        read_heat(&self.device()?)
    }

    fn reopen(&mut self) {
        if let Ok(nvml) = Nvml::init() {
            self.nvml = nvml;
        }
    }

    fn failed(&mut self) -> bool {
        if self.last_log.elapsed() < LOG {
            return false;
        }
        self.last_log = Instant::now();
        // Sem conseguir ler, não dá para dizer que está tudo bem.
        failed_since(self.start.elapsed()).unwrap_or(true)
    }

    fn note(&mut self, tweak: Tweak, end: Option<End>) -> Result<()> {
        let mut options = LOCAL_MACHINE.options();
        let key = options.create().write().volatile().open(NOTE_KEY)?;
        key.set_u32(note_name(tweak), end.map_or(0, |end| end as u32))?;
        Ok(())
    }

    fn tick(&mut self) -> Tick {
        let app = HANDLE(self.app.as_raw_handle());
        // SAFETY: o processo está aberto.
        let wait = unsafe { WaitForSingleObject(app, LOOK.as_millis() as u32) };
        let slept = asleep().saturating_sub(self.asleep) > ASLEEP;
        Tick {
            closed: wait != WAIT_TIMEOUT,
            slept,
        }
    }

    fn stopped(&self, tweak: Tweak) -> bool {
        self.signals.stopped(tweak)
    }

    fn begin_test(&mut self, duration: Duration) -> Result<()> {
        self.end_test();
        let process = Command::new(std::env::current_exe()?)
            .args([TEST, &duration.as_secs().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()?;
        self.test = Some(Test {
            process,
            limit: Instant::now() + duration + TEST_SLACK,
        });
        Ok(())
    }

    fn test_result(&mut self) -> Option<bool> {
        let Some(test) = &mut self.test else {
            return Some(false);
        };
        match test.process.try_wait() {
            Ok(Some(status)) => Some(status.success()),
            Ok(None) if Instant::now() < test.limit => None,
            _ => Some(false),
        }
    }

    fn end_test(&mut self) {
        if let Some(mut test) = self.test.take() {
            let _ = test.process.kill();
        }
    }

    fn ready(&mut self) {
        set(&self.signals.ready);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.end_test();
    }
}

/// O que o processo do teste faz.
pub fn test(seconds: &str) -> Answer {
    match seconds.parse() {
        Ok(seconds @ 1..=120) => {
            match pcmon_bench::is_steady(NVIDIA, Duration::from_secs(seconds)) {
                Ok(true) => Answer::Done,
                _ => Answer::Unstable,
            }
        }
        _ => Answer::BadOrder,
    }
}

/// Um relógio do Windows conta o tempo dormindo e o outro não.
fn asleep() -> Duration {
    let mut awake = 0;
    // SAFETY: `awake` vive durante a chamada.
    let all = unsafe {
        let _ = QueryUnbiasedInterruptTime(&mut awake);
        QueryInterruptTime()
    };
    Duration::from_micros(all.saturating_sub(awake) / 10)
}

/// O driver da placa registrou erro ou aviso no Windows nesse tempo.
fn failed_since(time: Duration) -> Result<bool> {
    let query = HSTRING::from(format!(
        "*[System[Provider[@Name='nvlddmkm' or @Name='Display'] \
         and (Level=1 or Level=2 or Level=3) \
         and TimeCreated[timediff(@SystemTime) <= {}]]]",
        time.as_millis()
    ));
    any_event(&query)
}

fn any_event(query: &HSTRING) -> Result<bool> {
    // SAFETY: os textos e a lista vivem durante as chamadas, e cada handle é fechado uma vez.
    unsafe {
        let found = EvtQuery(None, w!("System"), query, EvtQueryChannelPath.0)?;
        let mut events = [0isize];
        let mut count = 0;
        let next = EvtNext(found, &mut events, 1000, 0, &mut count);
        let _ = EvtClose(found);
        match next {
            Ok(()) => {
                let _ = EvtClose(EVT_HANDLE(events[0]));
                Ok(true)
            }
            Err(error) if error.code() == ERROR_NO_MORE_ITEMS.to_hresult() => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_reach_the_other_side() {
        let app = std::process::id();
        assert!(Signals::open(app).is_err());
        let ours = Signals::create(app).unwrap();
        let theirs = Signals::open(app).unwrap();
        ours.stop(Tweak::FanSpeed);
        assert!(theirs.stopped(Tweak::FanSpeed) && !theirs.stopped(Tweak::ClockOffset));
        set(&theirs.ready);
        assert!(ours.is_ready());
        // Recomeçar um não apaga o pedido do outro.
        ours.clear(&[Tweak::ClockOffset]);
        assert!(!ours.is_ready() && theirs.stopped(Tweak::FanSpeed));
        ours.clear(&[Tweak::FanSpeed]);
        assert!(!theirs.stopped(Tweak::FanSpeed));
    }

    #[test]
    fn it_finds_driver_failures_in_the_log() {
        // A busca de verdade é aceita pelo Windows, e o registro sempre tem algum evento.
        assert!(!failed_since(Duration::ZERO).unwrap());
        assert!(any_event(&HSTRING::from("*")).unwrap());
        assert!(any_event(&HSTRING::from("*[quebrada")).is_err());
    }

    #[test]
    fn it_knows_when_the_pc_restarted() {
        let now = crate::journal::now();
        let started = started_at();
        assert!(started < now && started > 1_600_000_000_000);
        assert!(asleep() < Duration::from_millis(now));
        assert_eq!(interrupted_since(started - 5000), Some(End::Restarted));
        assert_eq!(interrupted_since(now), None);
    }

    #[test]
    fn a_test_outside_the_limits_is_refused() {
        for seconds in ["", "0", "121", "-1", "x"] {
            assert_eq!(test(seconds), Answer::BadOrder);
        }
    }

    /// Só lê.
    #[test]
    fn reads_the_real_card_if_there_is_one() {
        println!("{:?}", read_card());
        let Ok(nvml) = Nvml::init() else { return };
        println!("{:?}", only_card(&nvml).map(|device| read_heat(&device)));
    }
}
