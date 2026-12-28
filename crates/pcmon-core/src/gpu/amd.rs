//! Placas AMD pela ADLX, a biblioteca oficial que vem com o driver (Adrenalin).
//!
//! As interfaces da ADLX são tabelas de funções do C++. As posições usadas aqui foram conferidas
//! compilando os cabeçalhos oficiais (`SDK/Include`, licença MIT). Só as funções de leitura são
//! chamadas. Ainda não testado em hardware real.

use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::library::Library;
use super::{AMD, Card};
use crate::model::{GpuInfo, GpuSample};

const OK: i32 = 0;
const BAD_VERSION: i32 = 5;
/// `ADLX_FULL_VERSION` dos cabeçalhos conferidos: 2.0.0.125.
const VERSION: u64 = (2 << 48) | 125;

type Initialize = unsafe extern "C" fn(u64, *mut *mut c_void) -> i32;
type Initialize2 = unsafe extern "C" fn(u64, *mut *mut c_void, *mut *mut c_void) -> i32;
type QueryVersion = unsafe extern "C" fn(*mut u64) -> i32;

type Get<T> = unsafe extern "system" fn(*mut c_void, *mut T) -> i32;
type GetFor = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32;
type GetAt = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
type GetBios = unsafe extern "system" fn(
    *mut c_void,
    *mut *const c_char,
    *mut *const c_char,
    *mut *const c_char,
) -> i32;

/// Posição de cada função nas tabelas.
mod slot {
    pub const RELEASE: usize = 1;
    pub mod system {
        pub const GPUS: usize = 1;
        pub const MONITORING: usize = 9;
    }
    pub mod list {
        pub const SIZE: usize = 3;
        pub const AT: usize = 11;
    }
    pub mod gpu {
        pub const TYPE: usize = 5;
        pub const NAME: usize = 7;
        pub const TOTAL_VRAM: usize = 11;
        pub const BIOS: usize = 13;
        pub const DEVICE: usize = 14;
        pub const BOARD: usize = 16;
        pub const BOARD_VENDOR: usize = 17;
    }
    pub mod monitoring {
        pub const CURRENT: usize = 18;
        pub const SUPPORTED: usize = 21;
    }
    /// Em `IADLXGPUMetricsSupport`.
    pub mod supported {
        pub const USAGE: usize = 3;
        pub const CLOCK: usize = 4;
        pub const VRAM_CLOCK: usize = 5;
        pub const TEMPERATURE: usize = 6;
        pub const POWER: usize = 8;
        pub const BOARD_POWER: usize = 9;
        pub const FAN: usize = 10;
        pub const VRAM: usize = 11;
    }
    /// Em `IADLXGPUMetrics`.
    pub mod metrics {
        pub const USAGE: usize = 4;
        pub const CLOCK: usize = 5;
        pub const VRAM_CLOCK: usize = 6;
        pub const TEMPERATURE: usize = 7;
        pub const POWER: usize = 9;
        pub const BOARD_POWER: usize = 10;
        pub const FAN: usize = 11;
        pub const VRAM: usize = 12;
    }
}

/// Um objeto da ADLX.
struct Object(*mut c_void);

impl Object {
    /// # Safety
    /// `F` precisa ser o tipo da função que está nessa posição.
    unsafe fn function<F: Copy>(&self, slot: usize) -> F {
        // SAFETY: o objeto começa com o ponteiro da tabela, e quem chama garante a posição e o tipo.
        unsafe {
            (*self.0.cast::<*const *const c_void>())
                .add(slot)
                .cast::<F>()
                .read()
        }
    }

    /// # Safety
    /// A função dessa posição precisa receber só um ponteiro de saída para `T`.
    unsafe fn get<T>(&self, slot: usize, mut value: T) -> Option<T> {
        // SAFETY: quem chama garante o tipo da função, e `value` é uma saída válida.
        let result = unsafe { self.function::<Get<T>>(slot)(self.0, &mut value) };
        (result == OK).then_some(value)
    }

    /// # Safety
    /// A função dessa posição precisa devolver um texto, que vale enquanto o objeto existir.
    unsafe fn text(&self, slot: usize) -> Option<String> {
        // SAFETY: quem chama garante a função.
        unsafe { read_text(self.get(slot, std::ptr::null())?) }
    }
}

/// # Safety
/// `text` precisa ser nulo ou um texto que termina em zero.
unsafe fn read_text(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: não é nulo, e quem chama garante o fim.
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Um objeto que recebemos e precisa ser devolvido.
struct Owned(Object);

impl Owned {
    fn new(result: i32, object: *mut c_void) -> Option<Self> {
        (result == OK && !object.is_null()).then(|| Self(Object(object)))
    }
}

impl std::ops::Deref for Owned {
    type Target = Object;
    fn deref(&self) -> &Object {
        &self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        type Release = unsafe extern "system" fn(*mut c_void) -> i32;
        // SAFETY: toda interface contada tem `Release` nesta posição, e o objeto é só nosso.
        unsafe { self.function::<Release>(slot::RELEASE)(self.0.0) };
    }
}

struct Adlx {
    system: Object,
    monitoring: Owned,
}

// SAFETY: a ADLX não liga os objetos a uma thread, e o `Mutex` deixa entrar uma de cada vez.
unsafe impl Send for Adlx {}

/// A ADLX é uma só por programa e encerrá-la invalida todos os objetos, por isso fica aberta até
/// o app fechar.
fn with<T>(read: impl FnOnce(&Adlx) -> Vec<T>) -> Vec<T> {
    static ADLX: OnceLock<Option<Mutex<Adlx>>> = OnceLock::new();
    ADLX.get_or_init(|| Adlx::open().map(Mutex::new))
        .as_ref()
        .map_or_else(Vec::new, |adlx| {
            read(&adlx.lock().unwrap_or_else(PoisonError::into_inner))
        })
}

pub fn samples() -> Vec<Card<GpuSample>> {
    with(|adlx| adlx.cards(|adlx, gpu| adlx.sample(gpu)))
}

pub fn info() -> Vec<Card<GpuInfo>> {
    with(|adlx| adlx.cards(|_, gpu| read_info(gpu)))
}

impl Adlx {
    fn open() -> Option<Self> {
        let library = Library::open("amdadlx64.dll")?;
        // SAFETY: são os tipos oficiais dessas funções (`ADLX.h`).
        let (initialize2, initialize, query) = unsafe {
            (
                library.get::<Initialize2>(c"ADLXInitialize2"),
                library.get::<Initialize>(c"ADLXInitialize"),
                library.get::<QueryVersion>(c"ADLXQueryFullVersion"),
            )
        };
        let start = |version: u64| {
            let (mut system, mut mapping) = (null_mut(), null_mut());
            // SAFETY: as saídas são válidas. As duas funções são do C, com esses parâmetros.
            let result = unsafe {
                match (initialize2, initialize) {
                    (Some(start), _) => start(version, &mut system, &mut mapping),
                    (None, Some(start)) => start(version, &mut system),
                    (None, None) => return (BAD_VERSION, system),
                }
            };
            (result, system)
        };
        let mut started = start(VERSION);
        if started.0 == BAD_VERSION {
            // O driver é mais antigo que os cabeçalhos. As funções usadas aqui estão nas mesmas
            // posições nas versões 1 e 2, então serve a versão que ele mesmo diz ter.
            let mut version = 0;
            // SAFETY: `version` é uma saída válida.
            let result = unsafe { query?(&mut version) };
            if result == OK && matches!(version >> 48, 1 | 2) {
                started = start(version);
            }
        }
        // SAFETY: em caso de sucesso, a ADLX devolve o sistema.
        (started.0 == OK).then(|| unsafe { Self::new(started.1) })?
    }

    /// # Safety
    /// `system` precisa ser nulo ou um `IADLXSystem`.
    unsafe fn new(system: *mut c_void) -> Option<Self> {
        if system.is_null() {
            return None;
        }
        let system = Object(system);
        // SAFETY: é a posição e o tipo de `GetPerformanceMonitoringServices`.
        let monitoring = unsafe { system.get(slot::system::MONITORING, null_mut()) }?;
        Some(Self {
            system,
            monitoring: Owned::new(OK, monitoring)?,
        })
    }

    fn cards<T>(&self, read: impl Fn(&Self, &Object) -> T) -> Vec<Card<T>> {
        // SAFETY: as posições e os tipos são os de `IADLXSystem` e `IADLXGPUList`.
        unsafe {
            let Some(list) = self
                .system
                .get(slot::system::GPUS, null_mut())
                .and_then(|list| Owned::new(OK, list))
            else {
                return Vec::new();
            };
            type Size = unsafe extern "system" fn(*mut c_void) -> u32;
            let size = list.function::<Size>(slot::list::SIZE)(list.0.0);
            (0..size)
                .filter_map(|index| {
                    let mut gpu = null_mut();
                    let result = list.function::<GetAt>(slot::list::AT)(list.0.0, index, &mut gpu);
                    let gpu = Owned::new(result, gpu)?;
                    let hex = |slot| {
                        let text = gpu.text(slot)?;
                        u32::from_str_radix(text.trim_start_matches("0x"), 16).ok()
                    };
                    let board = hex(slot::gpu::BOARD).zip(hex(slot::gpu::BOARD_VENDOR));
                    Some(Card {
                        vendor: AMD,
                        device: hex(slot::gpu::DEVICE),
                        board: board.map(|(board, vendor)| (board << 16) | vendor),
                        reading: read(self, &gpu),
                    })
                })
                .collect()
        }
    }

    fn sample(&self, gpu: &Object) -> GpuSample {
        let (name, integrated, vram_total_bytes) = about(gpu);
        let mut sample = GpuSample {
            name: name.unwrap_or_default(),
            integrated,
            vram_total_bytes,
            ..Default::default()
        };
        let one = |slot: usize| {
            let mut object = null_mut();
            // SAFETY: as duas funções recebem a placa e uma saída (`IADLXPerformanceMonitoringServices`).
            let result = unsafe {
                self.monitoring.function::<GetFor>(slot)(self.monitoring.0.0, gpu.0, &mut object)
            };
            Owned::new(result, object)
        };
        let Some(supported) = one(slot::monitoring::SUPPORTED) else {
            return sample;
        };
        // Uma placa que dorme para poupar energia não entrega medidas.
        let Some(metrics) = one(slot::monitoring::CURRENT) else {
            return sample;
        };
        // SAFETY: as posições de `supported` recebem um `adlx_bool`, que ocupa um byte. Em `metrics`,
        // uso, temperatura e consumo são `adlx_double`; clocks, ventoinha e memória, `adlx_int`.
        unsafe {
            let can = |slot| supported.get(slot, 0u8).is_some_and(|yes| yes != 0);
            let decimal = |can_slot, slot| can(can_slot).then(|| metrics.get(slot, f64::NAN))?;
            let whole = |can_slot, slot| can(can_slot).then(|| metrics.get(slot, -1i32))?;
            use slot::{metrics as m, supported as s};
            sample.usage_pct = decimal(s::USAGE, m::USAGE);
            sample.temperature_c = decimal(s::TEMPERATURE, m::TEMPERATURE);
            // A placa inteira, quando ela mede. Senão, só o chip.
            sample.power_w =
                decimal(s::BOARD_POWER, m::BOARD_POWER).or_else(|| decimal(s::POWER, m::POWER));
            sample.core_clock_mhz = whole(s::CLOCK, m::CLOCK).map(f64::from);
            sample.memory_clock_mhz = whole(s::VRAM_CLOCK, m::VRAM_CLOCK).map(f64::from);
            sample.fan_rpm = whole(s::FAN, m::FAN).map(f64::from);
            sample.vram_used_bytes = whole(s::VRAM, m::VRAM)
                .and_then(|mb| u64::try_from(mb).ok())
                .map(|mb| mb << 20);
        }
        sample
    }
}

/// Nome, se é integrada e memória.
fn about(gpu: &Object) -> (Option<String>, Option<bool>, Option<u64>) {
    // SAFETY: as posições e os tipos são os de `IADLXGPU`: o tipo é um enum do C, e a memória, um
    // `adlx_uint` em MB.
    unsafe {
        let integrated = match gpu.get(slot::gpu::TYPE, 0i32) {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        };
        let memory = gpu.get(slot::gpu::TOTAL_VRAM, 0u32);
        (
            gpu.text(slot::gpu::NAME),
            integrated,
            memory.filter(|mb| *mb > 0).map(|mb| u64::from(mb) << 20),
        )
    }
}

fn read_info(gpu: &Object) -> GpuInfo {
    let (name, integrated, vram_bytes) = about(gpu);
    let (mut part, mut version, mut date) = (std::ptr::null(), std::ptr::null(), std::ptr::null());
    // SAFETY: `BIOSInfo` devolve três textos, que valem enquanto a placa existir.
    let vbios = unsafe {
        let read = gpu.function::<GetBios>(slot::gpu::BIOS);
        let result = read(gpu.0, &mut part, &mut version, &mut date);
        if result == OK {
            read_text(version)
        } else {
            None
        }
    };
    GpuInfo {
        name,
        integrated,
        vbios,
        vram_bytes,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    thread_local! {
        /// Objetos entregues e ainda não devolvidos.
        static ALIVE: Cell<i32> = const { Cell::new(0) };
    }

    /// Uma ADLX de mentira: cada objeto é uma tabela de funções seguida dos dados.
    #[repr(C)]
    struct Fake {
        table: *const *const c_void,
        gpus: Vec<FakeGpu>,
        at: usize,
        monitoring_works: bool,
    }

    #[derive(Clone)]
    struct FakeGpu {
        name: &'static CStr,
        device: &'static CStr,
        kind: i32,
        asleep: bool,
        /// Sem suporte e sem leitura, a função não pode ser usada.
        fan: Option<i32>,
        temperature: f64,
        board_power: Option<f64>,
    }

    impl Default for FakeGpu {
        fn default() -> Self {
            Self {
                name: c"AMD Radeon de mentira",
                device: c"73BF",
                kind: 2,
                asleep: false,
                fan: Some(1500),
                temperature: 61.5,
                board_power: Some(203.0),
            }
        }
    }

    unsafe extern "system" fn unexpected() -> i32 {
        std::process::abort()
    }

    fn table(functions: &[(usize, *const c_void)]) -> *const *const c_void {
        let mut slots = vec![unexpected as *const c_void; 40];
        for (slot, function) in functions {
            slots[*slot] = *function;
        }
        Box::leak(slots.into_boxed_slice()).as_ptr()
    }

    fn give(from: &Fake, table: *const *const c_void, at: usize) -> *mut c_void {
        ALIVE.set(ALIVE.get() + 1);
        Box::into_raw(Box::new(Fake {
            table,
            gpus: from.gpus.clone(),
            at,
            monitoring_works: from.monitoring_works,
        }))
        .cast()
    }

    unsafe fn fake<'a>(this: *mut c_void) -> &'a Fake {
        unsafe { &*this.cast::<Fake>() }
    }

    unsafe fn gpu<'a>(this: *mut c_void) -> &'a FakeGpu {
        let fake = unsafe { fake(this) };
        &fake.gpus[fake.at]
    }

    unsafe extern "system" fn release(this: *mut c_void) -> i32 {
        ALIVE.set(ALIVE.get() - 1);
        drop(unsafe { Box::from_raw(this.cast::<Fake>()) });
        0
    }
    unsafe extern "system" fn gpus(this: *mut c_void, out: *mut *mut c_void) -> i32 {
        let table = table(&[
            (slot::RELEASE, release as *const c_void),
            (slot::list::SIZE, size as *const c_void),
            (slot::list::AT, at as *const c_void),
        ]);
        unsafe { *out = give(fake(this), table, 0) };
        OK
    }
    unsafe extern "system" fn size(this: *mut c_void) -> u32 {
        unsafe { fake(this) }.gpus.len() as u32
    }
    unsafe extern "system" fn at(this: *mut c_void, index: u32, out: *mut *mut c_void) -> i32 {
        let table = table(&[
            (slot::RELEASE, release as *const c_void),
            (slot::gpu::TYPE, kind as *const c_void),
            (slot::gpu::NAME, name as *const c_void),
            (slot::gpu::TOTAL_VRAM, total_vram as *const c_void),
            (slot::gpu::BIOS, bios as *const c_void),
            (slot::gpu::DEVICE, device as *const c_void),
            (slot::gpu::BOARD, board as *const c_void),
            (slot::gpu::BOARD_VENDOR, board_vendor as *const c_void),
        ]);
        unsafe { *out = give(fake(this), table, index as usize) };
        OK
    }
    unsafe extern "system" fn kind(this: *mut c_void, out: *mut i32) -> i32 {
        unsafe { *out = gpu(this).kind };
        OK
    }
    unsafe extern "system" fn name(this: *mut c_void, out: *mut *const c_char) -> i32 {
        unsafe { *out = gpu(this).name.as_ptr() };
        OK
    }
    unsafe extern "system" fn device(this: *mut c_void, out: *mut *const c_char) -> i32 {
        unsafe { *out = gpu(this).device.as_ptr() };
        OK
    }
    unsafe extern "system" fn board(_: *mut c_void, out: *mut *const c_char) -> i32 {
        unsafe { *out = c"0E3A".as_ptr() };
        OK
    }
    unsafe extern "system" fn board_vendor(_: *mut c_void, out: *mut *const c_char) -> i32 {
        unsafe { *out = c"1002".as_ptr() };
        OK
    }
    unsafe extern "system" fn total_vram(_: *mut c_void, out: *mut u32) -> i32 {
        unsafe { *out = 16_384 };
        OK
    }
    unsafe extern "system" fn bios(
        _: *mut c_void,
        part: *mut *const c_char,
        version: *mut *const c_char,
        date: *mut *const c_char,
    ) -> i32 {
        unsafe {
            *part = c"parte".as_ptr();
            *version = c"020.001".as_ptr();
            *date = c"data".as_ptr();
        }
        OK
    }
    unsafe extern "system" fn monitoring(this: *mut c_void, out: *mut *mut c_void) -> i32 {
        if !unsafe { fake(this) }.monitoring_works {
            return 3;
        }
        let table = table(&[
            (slot::RELEASE, release as *const c_void),
            (slot::monitoring::CURRENT, current as *const c_void),
            (slot::monitoring::SUPPORTED, supported as *const c_void),
        ]);
        unsafe { *out = give(fake(this), table, 0) };
        OK
    }
    unsafe extern "system" fn supported(
        _: *mut c_void,
        card: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32 {
        use slot::supported as s;
        let table = table(&[
            (slot::RELEASE, release as *const c_void),
            (s::USAGE, yes as *const c_void),
            (s::CLOCK, yes as *const c_void),
            (s::VRAM_CLOCK, no as *const c_void),
            (s::TEMPERATURE, yes as *const c_void),
            (s::POWER, yes as *const c_void),
            (s::BOARD_POWER, has_board_power as *const c_void),
            (s::FAN, has_fan as *const c_void),
            (s::VRAM, yes as *const c_void),
        ]);
        unsafe { *out = give(fake(card), table, fake(card).at) };
        OK
    }
    unsafe extern "system" fn yes(_: *mut c_void, out: *mut u8) -> i32 {
        unsafe { *out = 1 };
        OK
    }
    unsafe extern "system" fn no(_: *mut c_void, out: *mut u8) -> i32 {
        unsafe { *out = 0 };
        OK
    }
    unsafe extern "system" fn has_fan(this: *mut c_void, out: *mut u8) -> i32 {
        unsafe { *out = gpu(this).fan.is_some().into() };
        OK
    }
    unsafe extern "system" fn has_board_power(this: *mut c_void, out: *mut u8) -> i32 {
        unsafe { *out = gpu(this).board_power.is_some().into() };
        OK
    }
    unsafe extern "system" fn current(
        _: *mut c_void,
        card: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32 {
        use slot::metrics as m;
        if unsafe { gpu(card) }.asleep {
            return 14;
        }
        let table = table(&[
            (slot::RELEASE, release as *const c_void),
            (m::USAGE, usage as *const c_void),
            (m::CLOCK, clock as *const c_void),
            (m::TEMPERATURE, temperature as *const c_void),
            (m::POWER, power as *const c_void),
            (m::BOARD_POWER, board_power as *const c_void),
            (m::FAN, fan as *const c_void),
            (m::VRAM, vram as *const c_void),
        ]);
        unsafe { *out = give(fake(card), table, fake(card).at) };
        OK
    }
    unsafe extern "system" fn usage(_: *mut c_void, out: *mut f64) -> i32 {
        unsafe { *out = 97.0 };
        OK
    }
    unsafe extern "system" fn clock(_: *mut c_void, _: *mut i32) -> i32 {
        3
    }
    unsafe extern "system" fn temperature(this: *mut c_void, out: *mut f64) -> i32 {
        unsafe { *out = gpu(this).temperature };
        OK
    }
    unsafe extern "system" fn power(_: *mut c_void, out: *mut f64) -> i32 {
        unsafe { *out = 150.0 };
        OK
    }
    unsafe extern "system" fn board_power(this: *mut c_void, out: *mut f64) -> i32 {
        unsafe { *out = gpu(this).board_power.unwrap() };
        OK
    }
    unsafe extern "system" fn fan(this: *mut c_void, out: *mut i32) -> i32 {
        unsafe { *out = gpu(this).fan.unwrap() };
        OK
    }
    unsafe extern "system" fn vram(_: *mut c_void, out: *mut i32) -> i32 {
        unsafe { *out = 2048 };
        OK
    }

    fn open(gpu_list: Vec<FakeGpu>, monitoring_works: bool) -> Option<Adlx> {
        let table = table(&[
            (slot::system::GPUS, gpus as *const c_void),
            (slot::system::MONITORING, monitoring as *const c_void),
        ]);
        let system = Box::leak(Box::new(Fake {
            table,
            gpus: gpu_list,
            at: 0,
            monitoring_works,
        }));
        // SAFETY: a tabela tem as funções de `IADLXSystem` nas posições usadas.
        unsafe { Adlx::new((&raw mut *system).cast()) }
    }

    fn read(gpus: Vec<FakeGpu>) -> Vec<Card<GpuSample>> {
        let adlx = open(gpus, true).unwrap();
        let cards = adlx.cards(|adlx, gpu| adlx.sample(gpu));
        drop(adlx);
        assert_eq!(ALIVE.get(), 0, "sobrou objeto da ADLX sem devolver");
        cards
    }

    #[test]
    fn every_reading_comes_from_its_own_slot() {
        let card = &read(vec![FakeGpu::default()])[0];
        assert_eq!((card.device, card.board), (Some(0x73BF), Some(0x0E3A_1002)));
        let gpu = &card.reading;
        assert_eq!(gpu.name, "AMD Radeon de mentira");
        assert_eq!(gpu.integrated, Some(false));
        assert_eq!(gpu.usage_pct, Some(97.0));
        assert_eq!(gpu.temperature_c, Some(61.5));
        assert_eq!(gpu.power_w, Some(203.0));
        assert_eq!(gpu.fan_rpm, Some(1500.0));
        assert_eq!(gpu.vram_used_bytes, Some(2 << 30));
        assert_eq!(gpu.vram_total_bytes, Some(16 << 30));
        // Um a placa não mede, o outro falhou.
        assert_eq!((gpu.memory_clock_mhz, gpu.core_clock_mhz), (None, None));
    }

    #[test]
    fn two_cards_do_not_mix() {
        let integrated = FakeGpu {
            name: c"AMD Radeon Graphics",
            device: c"0x164E",
            kind: 1,
            fan: None,
            temperature: 45.0,
            board_power: None,
            ..Default::default()
        };
        let cards = read(vec![integrated, FakeGpu::default()]);
        assert_eq!(cards[0].device, Some(0x164E));
        assert_eq!(cards[0].reading.integrated, Some(true));
        assert_eq!(cards[0].reading.fan_rpm, None);
        assert_eq!(cards[0].reading.power_w, Some(150.0));
        assert_eq!(cards[1].reading.temperature_c, Some(61.5));
    }

    #[test]
    fn sleeping_card_has_a_name_and_no_readings() {
        let card = &read(vec![FakeGpu {
            asleep: true,
            ..Default::default()
        }])[0];
        assert_eq!(card.reading.name, "AMD Radeon de mentira");
        assert_eq!(card.reading.temperature_c, None);
        assert_eq!(card.reading.usage_pct, None);
    }

    #[test]
    fn old_driver_without_monitoring_is_not_read() {
        assert!(open(vec![FakeGpu::default()], false).is_none());
    }

    #[test]
    fn details_come_from_the_card() {
        let adlx = open(vec![FakeGpu::default()], true).unwrap();
        let info = adlx.cards(|_, gpu| read_info(gpu)).remove(0).reading;
        assert_eq!(info.vbios.as_deref(), Some("020.001"));
        assert_eq!(info.vram_bytes, Some(16 << 30));
    }
}
