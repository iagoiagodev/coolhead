//! Placas Intel pela Level Zero (Sysman), a biblioteca oficial que vem com o driver.
//!
//! Os formatos abaixo seguem `zes_api.h` (licença MIT), e os tamanhos foram conferidos compilando
//! esse cabeçalho. Só as funções de leitura são chamadas. Ainda não testado em hardware real.

use std::ffi::{CStr, c_void};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::library::Library;
use super::{Card, INTEL};
use crate::model::{GpuInfo, GpuSample};

const OK: i32 = 0;
type Handle = *mut c_void;

/// `zes_structure_type_t` de cada formato.
mod kind {
    pub const DEVICE: u32 = 0x1;
    pub const ENGINE: u32 = 0x5;
    pub const FREQUENCY: u32 = 0x9;
    pub const MEMORY: u32 = 0xb;
    pub const TEMPERATURE: u32 = 0x14;
    pub const FREQUENCY_STATE: u32 = 0x1b;
    pub const MEMORY_STATE: u32 = 0x1e;
}

#[repr(C)]
struct DeviceProperties {
    stype: u32,
    next: *const c_void,
    core_stype: u32,
    core_next: *const c_void,
    core_type: u32,
    vendor: u32,
    device: u32,
    flags: u32,
    /// Não usado aqui.
    core_rest: [u32; 20],
    name: [u8; 256],
    subdevices: u32,
    serial: [u8; 64],
    board: [u8; 64],
    brand: [u8; 64],
    model: [u8; 64],
    vendor_name: [u8; 64],
    driver: [u8; 64],
}
const INTEGRATED: u32 = 1;

#[repr(C)]
struct PartProperties<const N: usize> {
    stype: u32,
    next: *const c_void,
    /// `type` nos motores, clocks e sensores de temperatura.
    kind: u32,
    on_subdevice: u8,
    rest: [u64; N],
}

#[repr(C)]
struct MemoryProperties {
    stype: u32,
    next: *const c_void,
    kind: u32,
    on_subdevice: u8,
    subdevice: u32,
    location: u32,
    size: u64,
    bus_width: i32,
    channels: i32,
}

#[repr(C)]
struct TemperatureProperties {
    stype: u32,
    next: *const c_void,
    kind: u32,
    on_subdevice: u8,
    subdevice: u32,
    max: f64,
    flags: [u8; 8],
}

#[repr(C)]
struct FrequencyState {
    stype: u32,
    next: *const c_void,
    voltage: f64,
    request: f64,
    tdp: f64,
    efficient: f64,
    actual: f64,
    throttle: u32,
}

#[repr(C)]
struct MemoryState {
    stype: u32,
    next: *const c_void,
    health: u32,
    free: u64,
    size: u64,
}

/// Contadores que só sobem: o que interessa é a diferença entre duas leituras.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Counter {
    value: u64,
    time: u64,
}

const _: () = {
    assert!(size_of::<DeviceProperties>() == 776);
    assert!(std::mem::offset_of!(DeviceProperties, name) == 128);
    assert!(std::mem::offset_of!(DeviceProperties, driver) == 708);
    assert!(size_of::<PartProperties<1>>() == 32);
    assert!(size_of::<PartProperties<3>>() == 48);
    assert!(size_of::<MemoryProperties>() == 48);
    assert!(size_of::<TemperatureProperties>() == 48);
    assert!(std::mem::offset_of!(TemperatureProperties, max) == 32);
    assert!(size_of::<FrequencyState>() == 64);
    assert!(size_of::<MemoryState>() == 40);
};

type List = unsafe extern "C" fn(Handle, *mut u32, *mut Handle) -> i32;
type Read<T> = unsafe extern "C" fn(Handle, *mut T) -> i32;

/// As funções da biblioteca que o Coolhead usa.
#[derive(Clone, Copy)]
struct Functions {
    init: unsafe extern "C" fn(u32) -> i32,
    drivers: unsafe extern "C" fn(*mut u32, *mut Handle) -> i32,
    devices: List,
    device: Read<DeviceProperties>,
    engines: List,
    engine: Read<PartProperties<1>>,
    engine_activity: Read<Counter>,
    temperatures: List,
    temperature: Read<TemperatureProperties>,
    temperature_now: Read<f64>,
    frequencies: List,
    frequency: Read<PartProperties<3>>,
    frequency_now: Read<FrequencyState>,
    fans: List,
    fan_now: unsafe extern "C" fn(Handle, u32, *mut i32) -> i32,
    memories: List,
    memory: Read<MemoryProperties>,
    memory_now: Read<MemoryState>,
    card_power: Read<Handle>,
    energy: Read<Counter>,
}

impl Functions {
    fn open() -> Option<Self> {
        let library = Library::open("ze_loader.dll")?;
        // SAFETY: os tipos são os de `zes_api.h`.
        unsafe {
            Some(Self {
                init: library.get(c"zesInit")?,
                drivers: library.get(c"zesDriverGet")?,
                devices: library.get(c"zesDeviceGet")?,
                device: library.get(c"zesDeviceGetProperties")?,
                engines: library.get(c"zesDeviceEnumEngineGroups")?,
                engine: library.get(c"zesEngineGetProperties")?,
                engine_activity: library.get(c"zesEngineGetActivity")?,
                temperatures: library.get(c"zesDeviceEnumTemperatureSensors")?,
                temperature: library.get(c"zesTemperatureGetProperties")?,
                temperature_now: library.get(c"zesTemperatureGetState")?,
                frequencies: library.get(c"zesDeviceEnumFrequencyDomains")?,
                frequency: library.get(c"zesFrequencyGetProperties")?,
                frequency_now: library.get(c"zesFrequencyGetState")?,
                fans: library.get(c"zesDeviceEnumFans")?,
                fan_now: library.get(c"zesFanGetState")?,
                memories: library.get(c"zesDeviceEnumMemoryModules")?,
                memory: library.get(c"zesMemoryGetProperties")?,
                memory_now: library.get(c"zesMemoryGetState")?,
                card_power: library.get(c"zesDeviceGetCardPowerDomain")?,
                energy: library.get(c"zesPowerGetEnergyCounter")?,
            })
        }
    }
}

struct IntelCard {
    device: u32,
    integrated: bool,
    name: Option<String>,
    driver: Option<String>,
    engine: Option<Handle>,
    temperature: Option<(Handle, Option<f64>)>,
    core_clock: Option<Handle>,
    memory_clock: Option<Handle>,
    fan: Option<Handle>,
    /// Memória da própria placa, com a largura da ligação.
    memories: Vec<(Handle, u64, i32)>,
    power: Option<Handle>,
    last_activity: Option<Counter>,
    last_energy: Option<Counter>,
}

struct LevelZero {
    zes: Functions,
    cards: Vec<IntelCard>,
}

// SAFETY: a Level Zero aceita chamadas de qualquer thread, e o `Mutex` deixa entrar uma por vez.
unsafe impl Send for LevelZero {}

/// Fica aberta até o app fechar: a Level Zero não tem como ser encerrada.
fn with<T>(read: impl FnOnce(&mut LevelZero) -> Vec<T>) -> Vec<T> {
    static ZERO: OnceLock<Option<Mutex<LevelZero>>> = OnceLock::new();
    ZERO.get_or_init(|| Functions::open().and_then(LevelZero::new).map(Mutex::new))
        .as_ref()
        .map_or_else(Vec::new, |zero| {
            read(&mut zero.lock().unwrap_or_else(PoisonError::into_inner))
        })
}

pub fn samples() -> Vec<Card<GpuSample>> {
    with(LevelZero::samples)
}

pub fn info() -> Vec<Card<GpuInfo>> {
    with(|zero| zero.info())
}

/// Pergunta quantos existem e depois pede a lista.
fn list(call: impl Fn(*mut u32, *mut Handle) -> i32) -> Vec<Handle> {
    let mut count = 0;
    if call(&mut count, null_mut()) != OK || count == 0 {
        return Vec::new();
    }
    let mut handles = vec![null_mut(); count as usize];
    if call(&mut count, handles.as_mut_ptr()) != OK {
        return Vec::new();
    }
    handles.truncate(count as usize);
    handles.retain(|handle| !handle.is_null());
    handles
}

/// # Safety
/// `call` precisa ser uma função que preenche `T`, e `handle` do tipo que ela espera.
unsafe fn read<T>(call: Read<T>, handle: Handle, mut value: T) -> Option<T> {
    // SAFETY: `value` é uma saída válida, e quem chama garante o resto.
    (unsafe { call(handle, &mut value) } == OK).then_some(value)
}

fn text(bytes: &[u8]) -> Option<String> {
    let text = CStr::from_bytes_until_nul(bytes).ok()?.to_string_lossy();
    let text = text.trim();
    (!text.is_empty() && !text.eq_ignore_ascii_case("unknown")).then(|| text.to_owned())
}

/// Quanto o primeiro contador andou para cada passo do segundo.
fn rate(last: &mut Option<Counter>, now: Option<Counter>) -> Option<f64> {
    let old = std::mem::replace(last, now)?;
    let now = now?;
    let time = now.time.checked_sub(old.time).filter(|time| *time > 0)?;
    Some(now.value.checked_sub(old.value)? as f64 / time as f64)
}

impl LevelZero {
    fn new(zes: Functions) -> Option<Self> {
        // SAFETY: `zesInit` só recebe opções, e zero é o valor pedido.
        if unsafe { (zes.init)(0) } != OK {
            return None;
        }
        // SAFETY: as listas seguem o contrato de `zes_api.h`.
        let drivers = list(|count, out| unsafe { (zes.drivers)(count, out) });
        let cards = drivers
            .into_iter()
            .flat_map(|driver| list(|count, out| unsafe { (zes.devices)(driver, count, out) }))
            // SAFETY: os aparelhos acabaram de vir da biblioteca.
            .filter_map(|device| unsafe { IntelCard::open(&zes, device) })
            .collect();
        Some(Self { zes, cards })
    }

    fn samples(&mut self) -> Vec<Card<GpuSample>> {
        let zes = &self.zes;
        self.cards
            .iter_mut()
            .map(|card| Card {
                vendor: INTEL,
                device: Some(card.device),
                board: None,
                // SAFETY: tudo que a placa guarda veio desta biblioteca, que continua aberta.
                reading: unsafe { card.sample(zes) },
            })
            .collect()
    }

    fn info(&self) -> Vec<Card<GpuInfo>> {
        self.cards
            .iter()
            .map(|card| Card {
                vendor: INTEL,
                device: Some(card.device),
                board: None,
                reading: GpuInfo {
                    name: card.name.clone(),
                    integrated: Some(card.integrated),
                    driver: card.driver.clone(),
                    vram_bytes: card.memory_size(),
                    memory_bus_bits: match card.memories[..] {
                        [(_, _, width)] => u32::try_from(width).ok().filter(|width| *width > 0),
                        _ => None,
                    },
                    ..Default::default()
                },
            })
            .collect()
    }
}

impl IntelCard {
    /// # Safety
    /// `device` precisa ter vindo de `zesDeviceGet`.
    unsafe fn open(zes: &Functions, device: Handle) -> Option<Self> {
        // SAFETY: cada peça é lida com a função do seu tipo, e os formatos têm o `stype` certo.
        unsafe {
            let about = read(zes.device, device, DeviceProperties::empty())?;
            if about.vendor != INTEL {
                return None;
            }
            let parts = |call: List| list(|count, out| call(device, count, out));
            // Uma placa com vários blocos repete as peças em cada um. Vale a da placa inteira.
            let engines: Vec<_> = parts(zes.engines)
                .into_iter()
                .filter_map(|engine| {
                    let about = read(zes.engine, engine, PartProperties::empty(kind::ENGINE))?;
                    (about.on_subdevice == 0).then_some((engine, about.kind))
                })
                .collect();
            let clocks: Vec<_> = parts(zes.frequencies)
                .into_iter()
                .filter_map(|clock| {
                    let empty = PartProperties::empty(kind::FREQUENCY);
                    let about = read(zes.frequency, clock, empty)?;
                    (about.on_subdevice == 0).then_some((clock, about.kind))
                })
                .collect();
            let sensors: Vec<_> = parts(zes.temperatures)
                .into_iter()
                .filter_map(|sensor| {
                    let empty = TemperatureProperties::empty();
                    let about = read(zes.temperature, sensor, empty)?;
                    let max = Some(about.max).filter(|max| (60.0..=125.0).contains(max));
                    (about.on_subdevice == 0).then_some(((sensor, max), about.kind))
                })
                .collect();
            let integrated = about.flags & INTEGRATED != 0;
            let mut power = null_mut();
            // Numa integrada, o consumo é do processador inteiro.
            let has_power = !integrated && (zes.card_power)(device, &mut power) == OK;
            Some(Self {
                device: about.device,
                integrated,
                name: text(&about.name).or_else(|| text(&about.model)),
                driver: text(&about.driver),
                // ALL e, sem ele, 3D_RENDER_COMPUTE_ALL.
                engine: first_of(&engines, &[0, 11]),
                // GPU e, sem ele, GLOBAL.
                temperature: first_of(&sensors, &[1, 0]),
                core_clock: first_of(&clocks, &[0]),
                memory_clock: first_of(&clocks, &[1]),
                fan: parts(zes.fans).first().copied(),
                memories: parts(zes.memories)
                    .into_iter()
                    .filter_map(|memory| {
                        let about = read(zes.memory, memory, MemoryProperties::empty())?;
                        // DEVICE: a da placa, e não a do PC.
                        (about.location == 1).then_some((memory, about.size, about.bus_width))
                    })
                    .collect(),
                power: (has_power && !power.is_null()).then_some(power),
                last_activity: None,
                last_energy: None,
            })
        }
    }

    fn memory_size(&self) -> Option<u64> {
        let size = self.memories.iter().map(|(_, size, _)| size).sum();
        (!self.integrated && size > 0).then_some(size)
    }

    /// # Safety
    /// `zes` precisa ser a biblioteca que abriu esta placa.
    unsafe fn sample(&mut self, zes: &Functions) -> GpuSample {
        // SAFETY: cada peça é lida com a função do seu tipo.
        unsafe {
            let clock = |clock: Option<Handle>| {
                let state = read(zes.frequency_now, clock?, FrequencyState::empty())?;
                Some(state.actual)
            };
            let fan = |unit: u32| {
                let mut speed = -1;
                let result = (zes.fan_now)(self.fan?, unit, &mut speed);
                (result == OK && speed >= 0).then(|| f64::from(speed))
            };
            let states: Option<Vec<_>> = self
                .memories
                .iter()
                .map(|(memory, ..)| read(zes.memory_now, *memory, MemoryState::empty()))
                .collect();
            let states = states.filter(|states| !states.is_empty() && !self.integrated);
            let activity = self
                .engine
                .and_then(|engine| read(zes.engine_activity, engine, Counter::default()));
            let energy = self
                .power
                .and_then(|power| read(zes.energy, power, Counter::default()));
            let temperature = self
                .temperature
                .and_then(|(sensor, _)| read(zes.temperature_now, sensor, f64::NAN));
            GpuSample {
                name: self.name.clone().unwrap_or_default(),
                integrated: Some(self.integrated),
                temperature_c: temperature,
                temperature_max_c: self.temperature.and_then(|(_, max)| max),
                core_clock_mhz: clock(self.core_clock),
                memory_clock_mhz: clock(self.memory_clock),
                fan_rpm: fan(0),
                fan_pct: fan(1),
                vram_total_bytes: states
                    .as_ref()
                    .map(|states| states.iter().map(|state| state.size).sum())
                    .or(self.memory_size()),
                vram_used_bytes: states.and_then(|states| {
                    states
                        .iter()
                        .map(|state| state.size.checked_sub(state.free))
                        .sum()
                }),
                // As duas contas de tempo podem se desencontrar um pouco em 100%.
                usage_pct: rate(&mut self.last_activity, activity)
                    .filter(|share| *share <= 1.05)
                    .map(|share| (share * 100.0).min(100.0)),
                // Microjoules por microssegundo são watts.
                power_w: rate(&mut self.last_energy, energy),
                ..Default::default()
            }
        }
    }
}

fn first_of<T: Copy>(parts: &[(T, u32)], kinds: &[u32]) -> Option<T> {
    kinds
        .iter()
        .find_map(|kind| parts.iter().find(|(_, other)| other == kind))
        .map(|(part, _)| *part)
}

impl DeviceProperties {
    fn empty() -> Self {
        Self {
            stype: kind::DEVICE,
            next: null(),
            core_stype: 0,
            core_next: null(),
            core_type: 0,
            vendor: 0,
            device: 0,
            flags: 0,
            core_rest: [0; 20],
            name: [0; 256],
            subdevices: 0,
            serial: [0; 64],
            board: [0; 64],
            brand: [0; 64],
            model: [0; 64],
            vendor_name: [0; 64],
            driver: [0; 64],
        }
    }
}

impl<const N: usize> PartProperties<N> {
    fn empty(stype: u32) -> Self {
        Self {
            stype,
            next: null(),
            kind: u32::MAX,
            on_subdevice: 0,
            rest: [0; N],
        }
    }
}

impl MemoryProperties {
    fn empty() -> Self {
        Self {
            stype: kind::MEMORY,
            next: null(),
            kind: 0,
            on_subdevice: 0,
            subdevice: 0,
            location: 0,
            size: 0,
            bus_width: -1,
            channels: -1,
        }
    }
}

impl TemperatureProperties {
    fn empty() -> Self {
        Self {
            stype: kind::TEMPERATURE,
            next: null(),
            kind: u32::MAX,
            on_subdevice: 0,
            subdevice: 0,
            max: 0.0,
            flags: [0; 8],
        }
    }
}

impl FrequencyState {
    fn empty() -> Self {
        Self {
            stype: kind::FREQUENCY_STATE,
            next: null(),
            voltage: -1.0,
            request: -1.0,
            tdp: -1.0,
            efficient: -1.0,
            actual: -1.0,
            throttle: 0,
        }
    }
}

impl MemoryState {
    fn empty() -> Self {
        Self {
            stype: kind::MEMORY_STATE,
            next: null(),
            health: 0,
            free: 0,
            size: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    // Aparelhos de mentira: 1 é uma placa dedicada, 2 é uma integrada. As peças têm outros números.
    const DEDICATED: usize = 1;
    const INSIDE: usize = 2;

    thread_local! {
        static DEVICES: Cell<&'static [usize]> = const { Cell::new(&[]) };
        static STEP: Cell<u64> = const { Cell::new(0) };
        static BROKEN: Cell<bool> = const { Cell::new(false) };
    }

    unsafe fn give(items: &[usize], count: *mut u32, out: *mut Handle) -> i32 {
        unsafe {
            if out.is_null() {
                *count = items.len() as u32;
                return OK;
            }
            for (index, item) in items.iter().take(*count as usize).enumerate() {
                *out.add(index) = *item as Handle;
            }
        }
        OK
    }

    unsafe extern "C" fn init(_: u32) -> i32 {
        if BROKEN.get() { 0x7800_0001 } else { OK }
    }
    unsafe extern "C" fn drivers(count: *mut u32, out: *mut Handle) -> i32 {
        unsafe { give(&[9], count, out) }
    }
    unsafe extern "C" fn devices(_: Handle, count: *mut u32, out: *mut Handle) -> i32 {
        unsafe { give(DEVICES.get(), count, out) }
    }
    unsafe extern "C" fn device(device: Handle, out: *mut DeviceProperties) -> i32 {
        let out = unsafe { &mut *out };
        assert_eq!(out.stype, kind::DEVICE);
        out.vendor = INTEL;
        let integrated = device as usize == INSIDE;
        out.device = if integrated { 0xA780 } else { 0x56A0 };
        out.flags = u32::from(integrated);
        out.name[..5].copy_from_slice(b"Placa");
        out.driver[..7].copy_from_slice(b"unknown");
        OK
    }
    unsafe extern "C" fn engines(_: Handle, count: *mut u32, out: *mut Handle) -> i32 {
        unsafe { give(&[21, 20], count, out) }
    }
    unsafe extern "C" fn engine(engine: Handle, out: *mut PartProperties<1>) -> i32 {
        let out = unsafe { &mut *out };
        assert_eq!(out.stype, kind::ENGINE);
        out.kind = if engine as usize == 20 { 0 } else { 5 };
        OK
    }
    unsafe extern "C" fn engine_activity(engine: Handle, out: *mut Counter) -> i32 {
        assert_eq!(engine as usize, 20);
        let step = STEP.get();
        unsafe {
            *out = Counter {
                value: step * 400_000,
                time: step * 1_000_000,
            }
        };
        OK
    }
    unsafe extern "C" fn temperatures(_: Handle, count: *mut u32, out: *mut Handle) -> i32 {
        unsafe { give(&[30, 31], count, out) }
    }
    unsafe extern "C" fn temperature(sensor: Handle, out: *mut TemperatureProperties) -> i32 {
        let out = unsafe { &mut *out };
        assert_eq!(out.stype, kind::TEMPERATURE);
        out.kind = if sensor as usize == 31 { 1 } else { 0 };
        out.max = 100.0;
        OK
    }
    unsafe extern "C" fn temperature_now(sensor: Handle, out: *mut f64) -> i32 {
        unsafe { *out = sensor as usize as f64 + 20.0 };
        OK
    }
    unsafe extern "C" fn frequencies(_: Handle, count: *mut u32, out: *mut Handle) -> i32 {
        unsafe { give(&[40, 41], count, out) }
    }
    unsafe extern "C" fn frequency(clock: Handle, out: *mut PartProperties<3>) -> i32 {
        let out = unsafe { &mut *out };
        assert_eq!(out.stype, kind::FREQUENCY);
        out.kind = clock as usize as u32 - 40;
        OK
    }
    unsafe extern "C" fn frequency_now(clock: Handle, out: *mut FrequencyState) -> i32 {
        let out = unsafe { &mut *out };
        assert_eq!(out.stype, kind::FREQUENCY_STATE);
        if clock as usize == 40 {
            out.actual = 2400.0;
            return OK;
        }
        0x7800_0003
    }
    unsafe extern "C" fn fans(device: Handle, count: *mut u32, out: *mut Handle) -> i32 {
        let fans: &[usize] = if device as usize == INSIDE {
            &[]
        } else {
            &[50]
        };
        unsafe { give(fans, count, out) }
    }
    unsafe extern "C" fn fan_now(_: Handle, unit: u32, out: *mut i32) -> i32 {
        unsafe { *out = if unit == 0 { 1200 } else { -1 } };
        OK
    }
    unsafe extern "C" fn memories(_: Handle, count: *mut u32, out: *mut Handle) -> i32 {
        unsafe { give(&[60, 61], count, out) }
    }
    unsafe extern "C" fn memory(memory: Handle, out: *mut MemoryProperties) -> i32 {
        let out = unsafe { &mut *out };
        assert_eq!(out.stype, kind::MEMORY);
        out.location = if memory as usize == 60 { 1 } else { 0 };
        out.size = 16 << 30;
        out.bus_width = 256;
        OK
    }
    unsafe extern "C" fn memory_now(memory: Handle, out: *mut MemoryState) -> i32 {
        assert_eq!(memory as usize, 60);
        let out = unsafe { &mut *out };
        out.size = 16 << 30;
        out.free = 13 << 30;
        OK
    }
    unsafe extern "C" fn card_power(_: Handle, out: *mut Handle) -> i32 {
        unsafe { *out = 70 as Handle };
        OK
    }
    unsafe extern "C" fn energy(_: Handle, out: *mut Counter) -> i32 {
        let step = STEP.get();
        unsafe {
            *out = Counter {
                value: step * 120_000_000,
                time: step * 1_000_000,
            }
        };
        OK
    }

    const FAKE: Functions = Functions {
        init,
        drivers,
        devices,
        device,
        engines,
        engine,
        engine_activity,
        temperatures,
        temperature,
        temperature_now,
        frequencies,
        frequency,
        frequency_now,
        fans,
        fan_now,
        memories,
        memory,
        memory_now,
        card_power,
        energy,
    };

    fn open(devices: &'static [usize]) -> LevelZero {
        DEVICES.set(devices);
        LevelZero::new(FAKE).unwrap()
    }

    #[test]
    fn usage_and_power_need_two_readings() {
        let mut zero = open(&[DEDICATED]);
        STEP.set(1);
        let first = zero.samples().remove(0);
        assert_eq!(first.device, Some(0x56A0));
        assert_eq!(
            (first.reading.usage_pct, first.reading.power_w),
            (None, None)
        );
        STEP.set(2);
        let gpu = zero.samples().remove(0).reading;
        assert_eq!(gpu.usage_pct, Some(40.0));
        assert_eq!(gpu.power_w, Some(120.0));
        assert_eq!(gpu.temperature_c, Some(51.0));
        assert_eq!(gpu.temperature_max_c, Some(100.0));
        assert_eq!(gpu.core_clock_mhz, Some(2400.0));
        assert_eq!(gpu.memory_clock_mhz, None);
        assert_eq!((gpu.fan_rpm, gpu.fan_pct), (Some(1200.0), None));
        assert_eq!(gpu.vram_used_bytes, Some(3 << 30));
        assert_eq!(gpu.vram_total_bytes, Some(16 << 30));
        // O relógio da placa não andou: não dá para fazer a conta.
        assert_eq!(zero.samples()[0].reading.usage_pct, None);
        // O contador voltou para trás.
        STEP.set(1);
        assert_eq!(zero.samples()[0].reading.power_w, None);
    }

    #[test]
    fn integrated_card_has_no_fan_power_or_own_memory() {
        let mut zero = open(&[INSIDE, DEDICATED]);
        STEP.set(1);
        zero.samples();
        STEP.set(2);
        let cards = zero.samples();
        let gpu = &cards[0].reading;
        assert_eq!(gpu.integrated, Some(true));
        assert_eq!((gpu.fan_rpm, gpu.power_w), (None, None));
        assert_eq!((gpu.vram_used_bytes, gpu.vram_total_bytes), (None, None));
        assert_eq!(gpu.usage_pct, Some(40.0));
        assert_eq!(cards[1].reading.integrated, Some(false));
    }

    #[test]
    fn library_that_does_not_start_is_not_read() {
        BROKEN.set(true);
        assert!(LevelZero::new(FAKE).is_none());
    }

    #[test]
    fn details_skip_what_the_driver_does_not_know() {
        let info = open(&[DEDICATED]).info().remove(0).reading;
        assert_eq!(info.name.as_deref(), Some("Placa"));
        assert_eq!(info.driver, None);
        assert_eq!(info.memory_bus_bits, Some(256));
    }
}
