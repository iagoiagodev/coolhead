//! O que o Windows sabe das placas sem ajuda do fabricante: quais existem (DXGI), se são integradas
//! (DXCore), e o uso e a memória, os mesmos números do Gerenciador de Tarefas.

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::DXCore::{
    IDXCoreAdapter, IDXCoreAdapterFactory, IsIntegrated as IS_INTEGRATED,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1,
};
use windows::core::{GUID, HRESULT, Interface};

use super::library::Library;
use crate::pdh::{Counter, Query};

/// O desenhista por software do Windows, que não é uma placa.
const MICROSOFT: u32 = 0x1414;

#[derive(Debug, Clone)]
pub struct Adapter {
    /// Vale até o PC reiniciar. É assim que o Windows separa os contadores de cada placa.
    pub luid: i64,
    pub vendor: u32,
    pub device: u32,
    pub board: u32,
    pub name: String,
    pub driver: Option<String>,
    /// Memória só dela. Numa integrada, é um pedaço da memória do PC.
    pub memory: u64,
    pub integrated: Option<bool>,
}

impl Adapter {
    pub fn own_memory(&self, integrated: Option<bool>) -> Option<u64> {
        (integrated != Some(true) && self.memory > 0).then_some(self.memory)
    }
}

pub struct WindowsCards {
    factory: Option<IDXGIFactory1>,
    adapters: Vec<Adapter>,
    /// Só existe depois que alguma placa precisou.
    counters: Option<Counters>,
}

struct Counters {
    query: Query,
    engines: Option<Counter>,
    memory: Option<Counter>,
}

/// Uso e memória de cada placa numa leitura.
#[derive(Default)]
pub struct Load {
    usage: HashMap<i64, f64>,
    memory: HashMap<i64, f64>,
}

impl Load {
    pub fn usage_pct(&self, luid: i64) -> Option<f64> {
        self.usage.get(&luid).copied()
    }

    pub fn memory(&self, luid: i64) -> Option<u64> {
        self.memory.get(&luid).map(|bytes| *bytes as u64)
    }
}

impl WindowsCards {
    pub fn new() -> Self {
        Self {
            factory: None,
            adapters: Vec::new(),
            counters: None,
        }
    }

    /// Procura de novo quando uma placa entra, sai ou troca de driver.
    pub fn adapters(&mut self) -> Vec<Adapter> {
        // SAFETY: a fábrica está aberta.
        let current = self
            .factory
            .as_ref()
            .is_some_and(|factory| unsafe { factory.IsCurrent() }.as_bool());
        if !current {
            // SAFETY: chamada sem parâmetros.
            self.factory = unsafe { CreateDXGIFactory1() }.ok();
            self.adapters = self.factory.as_ref().map_or_else(Vec::new, list);
        }
        self.adapters.clone()
    }

    pub fn load(&mut self) -> Load {
        if self.counters.is_none() {
            self.counters = Counters::new();
        }
        self.counters
            .as_ref()
            .map_or_else(Load::default, Counters::read)
    }
}

impl Counters {
    fn new() -> Option<Self> {
        let query = Query::new().ok()?;
        Some(Self {
            engines: query.add(r"\GPU Engine(*)\Utilization Percentage"),
            memory: query.add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            query,
        })
    }

    fn read(&self) -> Load {
        if self.query.collect().is_err() {
            return Load::default();
        }
        Load {
            usage: busiest_engine(&self.query.values(self.engines)),
            memory: by_adapter(&self.query.values(self.memory)),
        }
    }
}

fn list(factory: &IDXGIFactory1) -> Vec<Adapter> {
    let kinds = Kinds::open();
    let mut adapters: Vec<Adapter> = Vec::new();
    for index in 0.. {
        // SAFETY: a fábrica está aberta. Depois da última placa vem um erro.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        // SAFETY: o adaptador está aberto.
        let Ok(about) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let luid = number(about.AdapterLuid);
        if about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
            || about.VendorId == MICROSOFT
            || adapters.iter().any(|known| known.luid == luid)
        {
            continue;
        }
        let name = &about.Description;
        let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        adapters.push(Adapter {
            luid,
            vendor: about.VendorId,
            device: about.DeviceId,
            board: about.SubSysId,
            name: String::from_utf16_lossy(&name[..end]).trim().to_owned(),
            driver: driver_version(&adapter),
            memory: about.DedicatedVideoMemory as u64,
            integrated: kinds
                .as_ref()
                .and_then(|kinds| kinds.is_integrated(about.AdapterLuid)),
        });
    }
    adapters
}

fn number(luid: LUID) -> i64 {
    (i64::from(luid.HighPart) << 32) | i64::from(luid.LowPart)
}

fn driver_version(adapter: &IDXGIAdapter1) -> Option<String> {
    // SAFETY: o adaptador está aberto e o identificador é válido.
    let version = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok()?;
    let part = |shift: u32| (version >> shift) & 0xFFFF;
    Some(format!(
        "{}.{}.{}.{}",
        part(48),
        part(32),
        part(16),
        part(0)
    ))
}

/// Diz se a placa vem dentro do processador. O DXCore só existe do Windows 10 2004 em diante, por
/// isso é aberto na hora.
struct Kinds(IDXCoreAdapterFactory);

impl Kinds {
    fn open() -> Option<Self> {
        type Create = unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
        let library = Library::open("dxcore.dll")?;
        // SAFETY: é o tipo oficial de DXCoreCreateAdapterFactory.
        let create: Create = unsafe { library.get(c"DXCoreCreateAdapterFactory") }?;
        let mut factory = std::ptr::null_mut();
        // SAFETY: os dois ponteiros são válidos.
        unsafe { create(&IDXCoreAdapterFactory::IID, &mut factory) }
            .ok()
            .ok()?;
        if factory.is_null() {
            return None;
        }
        // SAFETY: em caso de sucesso, `factory` é a interface pedida e já conta uma referência.
        Some(Self(unsafe { IDXCoreAdapterFactory::from_raw(factory) }))
    }

    fn is_integrated(&self, luid: LUID) -> Option<bool> {
        let mut integrated = 0u8;
        // SAFETY: a propriedade ocupa um byte, e `integrated` recebe esse byte.
        unsafe {
            let adapter: IDXCoreAdapter = self.0.GetAdapterByLuid(&luid).ok()?;
            if !adapter.IsPropertySupported(IS_INTEGRATED) {
                return None;
            }
            adapter
                .GetProperty(IS_INTEGRATED, 1, (&raw mut integrated).cast())
                .ok()?;
        }
        Some(integrated != 0)
    }
}

/// `luid_0xALTO_0xBAIXO` no nome de um contador.
fn luid_of(instance: &str) -> Option<i64> {
    let mut parts = instance.split_once("luid_0x")?.1.split('_');
    let high = i64::from_str_radix(parts.next()?, 16).ok()?;
    let low = i64::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok()?;
    Some((high << 32) | low)
}

/// Soma os programas em cada motor da placa e fica com o motor mais ocupado, como o Gerenciador
/// de Tarefas.
fn busiest_engine(values: &BTreeMap<String, f64>) -> HashMap<i64, f64> {
    let mut engines: HashMap<(i64, &str), f64> = HashMap::new();
    for (instance, value) in values {
        let Some(luid) = luid_of(instance) else {
            continue;
        };
        let Some((_, engine)) = instance.split_once("_phys_") else {
            continue;
        };
        *engines.entry((luid, engine)).or_default() += value;
    }
    let mut usage = HashMap::new();
    for ((luid, _), value) in engines {
        let busiest = usage.entry(luid).or_insert(0.0_f64);
        *busiest = busiest.max(value).min(100.0);
    }
    usage
}

fn by_adapter(values: &BTreeMap<String, f64>) -> HashMap<i64, f64> {
    let mut total = HashMap::new();
    for (instance, value) in values {
        if let Some(luid) = luid_of(instance) {
            *total.entry(luid).or_insert(0.0) += value;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_are_split_by_card() {
        let values = BTreeMap::from(
            [
                (
                    "pid_1_luid_0x00000000_0x0000C5B4_phys_0_eng_0_engtype_3D",
                    30.0,
                ),
                (
                    "pid_2_luid_0x00000000_0x0000C5B4_phys_0_eng_0_engtype_3D",
                    15.0,
                ),
                (
                    "pid_1_luid_0x00000000_0x0000C5B4_phys_0_eng_3_engtype_Copy",
                    20.0,
                ),
                (
                    "pid_1_luid_0x00000001_0x0000C5B4_phys_0_eng_0_engtype_3D",
                    140.0,
                ),
                ("sem placa", 99.0),
            ]
            .map(|(name, value)| (name.to_owned(), value)),
        );
        let usage = busiest_engine(&values);
        assert_eq!(usage.len(), 2);
        assert_eq!(usage[&0xC5B4], 45.0);
        assert_eq!(usage[&((1 << 32) | 0xC5B4)], 100.0);
    }

    #[test]
    fn memory_is_split_by_card() {
        let name = "luid_0x00000000_0x0000C5B4_phys_0".to_owned();
        let load = Load {
            memory: by_adapter(&BTreeMap::from([(name, 1024.0)])),
            ..Default::default()
        };
        assert_eq!(load.memory(0xC5B4), Some(1024));
        assert_eq!(load.memory(1), None);
        assert_eq!(load.usage_pct(0xC5B4), None);
    }

    /// Usa os contadores de verdade deste PC. Sem placa de vídeo, não há o que conferir.
    #[test]
    fn real_counters_know_every_card() {
        let mut cards = WindowsCards::new();
        let adapters = cards.adapters();
        cards.load();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let load = cards.load();
        for adapter in adapters {
            assert!(!adapter.name.is_empty() && adapter.vendor != MICROSOFT);
            if let Some(usage) = load.usage_pct(adapter.luid) {
                assert!((0.0..=100.0).contains(&usage));
            }
        }
    }
}
