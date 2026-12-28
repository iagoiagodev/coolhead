//! Temperatura e consumo do processador, pelo driver PawnIO. Só leitura: dos módulos usados aqui,
//! nenhuma função de escrita é chamada.

use std::time::Instant;

use anyhow::Result;
use raw_cpuid::CpuId;

use crate::model::CpuDriverState;
use crate::pawnio::{Module, SharedLock, Unavailable};

/// Uma linha por limite: a temperatura e os modelos.
const LIMITS: &str = include_str!("cpu_limits.txt");
const AMD_MODULE: &[u8] = include_bytes!("../pawnio/AMDFamily17.bin");
const INTEL_MODULE: &[u8] = include_bytes!("../pawnio/IntelMSR.bin");

const AMD_POWER_UNIT: u64 = 0xC001_0299;
const AMD_PACKAGE_ENERGY: u64 = 0xC001_029B;
const SMN_TEMPERATURE: u64 = 0x0005_9800;

// Manual da Intel (SDM), volume 4.
const INTEL_TEMPERATURE_TARGET: u64 = 0x1A2;
const INTEL_PACKAGE_THERMAL: u64 = 0x1B1;
const INTEL_POWER_UNIT: u64 = 0x606;
const INTEL_PACKAGE_ENERGY: u64 = 0x611;

/// Acima disto não é um processador de PC, é leitura errada.
const POWER_MAX_W: f64 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cpu {
    Amd,
    Intel { model: u8 },
}

pub struct CpuDriver {
    state: CpuDriverState,
    reader: Option<Reader>,
}

enum Reader {
    Amd(AmdReader),
    Intel(IntelReader<Module>),
}

impl CpuDriver {
    pub fn open() -> Self {
        let Some(cpu) = this_cpu() else {
            return Self::without_reader(CpuDriverState::UnsupportedCpu);
        };
        let module = Module::open(match cpu {
            Cpu::Amd => AMD_MODULE,
            Cpu::Intel { .. } => INTEL_MODULE,
        });
        let module = match module {
            Ok(module) => module,
            Err(reason) => {
                return Self::without_reader(match reason {
                    Unavailable::NotInstalled => CpuDriverState::NotInstalled,
                    Unavailable::NeedsAdministrator => CpuDriverState::NeedsService,
                    Unavailable::Failed => CpuDriverState::Failed,
                });
            }
        };
        let reader = match cpu {
            Cpu::Amd => AmdReader::new(module, tctl_offset(&cpu_name())).map(Reader::Amd),
            Cpu::Intel { model } => IntelReader::new(module, model).map(Reader::Intel),
        };
        match reader {
            Ok(reader) => Self {
                state: CpuDriverState::Ready,
                reader: Some(reader),
            },
            Err(_) => Self::without_reader(CpuDriverState::Failed),
        }
    }

    fn without_reader(state: CpuDriverState) -> Self {
        Self {
            state,
            reader: None,
        }
    }

    pub fn state(&self) -> CpuDriverState {
        self.state
    }

    pub fn temperature_c(&self) -> Option<f64> {
        match self.reader.as_ref()? {
            Reader::Amd(reader) => reader.temperature_c(),
            Reader::Intel(reader) => reader.temperature_c(),
        }
    }

    /// O limite que o próprio processador informa. Só a Intel informa.
    pub fn temperature_max_c(&self) -> Option<f64> {
        match self.reader.as_ref()? {
            Reader::Amd(_) => None,
            Reader::Intel(reader) => Some(reader.limit_c),
        }
    }

    /// Média desde a leitura anterior. A primeira chamada não tem com o que comparar.
    pub fn power_w(&mut self) -> Option<f64> {
        match self.reader.as_mut()? {
            Reader::Amd(reader) => reader.power_w(),
            Reader::Intel(reader) => reader.power_w(),
        }
    }
}

/// Os que os módulos do PawnIO sabem ler. Nos outros, a temperatura fica sem leitura.
pub fn is_supported_cpu() -> bool {
    this_cpu().is_some()
}

fn this_cpu() -> Option<Cpu> {
    let cpuid = CpuId::new();
    let vendor = cpuid.get_vendor_info()?;
    let feature = cpuid.get_feature_info()?;
    let package_sensor = cpuid
        .get_thermal_power_info()
        .is_some_and(|info| info.has_ptm());
    known_cpu(
        vendor.as_str(),
        feature.family_id(),
        feature.model_id(),
        package_sensor,
    )
}

fn known_cpu(vendor: &str, family: u8, model: u8, package_sensor: bool) -> Option<Cpu> {
    match vendor {
        // Ryzen e parentes.
        "AuthenticAMD" if (0x17..=0x1A).contains(&family) => Some(Cpu::Amd),
        // Core e parentes, de 2011 para cá: os que dizem ter um sensor do processador inteiro.
        "GenuineIntel" if family == 6 && package_sensor => Some(Cpu::Intel { model }),
        _ => None,
    }
}

fn cpu_name() -> String {
    CpuId::new()
        .get_processor_brand_string()
        .map_or_else(String::new, |brand| brand.as_str().to_string())
}

/// Temperatura máxima deste processador, segundo a AMD. Na Intel, quem diz é o próprio
/// processador, em [`CpuDriver::temperature_max_c`].
pub fn temperature_max_c() -> Option<f64> {
    limit_of(&cpu_name())
}

fn limit_of(name: &str) -> Option<f64> {
    // "AMD Ryzen 5 5600 6-Core Processor", "AMD Ryzen 7 PRO 5850U with Radeon Graphics".
    let mut words = name.strip_prefix("AMD Ryzen ")?.split_whitespace().skip(1);
    let model = match words.next()? {
        "PRO" => format!("PRO-{}", words.next()?),
        model => model.to_string(),
    };
    LIMITS.lines().find_map(|line| {
        let mut parts = line.split(' ');
        let limit = parts.next()?.parse().ok()?;
        parts.any(|part| part == model).then_some(limit)
    })
}

struct AmdReader {
    module: Module,
    pci: SharedLock,
    offset: f64,
    joules_per_unit: f64,
    energy: Energy,
}

impl AmdReader {
    fn new(module: Module, offset: f64) -> Result<Self> {
        let unit = module.read("ioctl_read_msr", &[AMD_POWER_UNIT])?;
        Ok(Self {
            module,
            pci: SharedLock::pci()?,
            offset,
            joules_per_unit: joules_per_unit(unit),
            energy: Energy::default(),
        })
    }

    fn temperature_c(&self) -> Option<f64> {
        let raw = self
            .pci
            .with(|| self.module.read("ioctl_read_smn", &[SMN_TEMPERATURE]))?
            .ok()?;
        Some(tctl(raw)? + self.offset)
    }

    fn power_w(&mut self) -> Option<f64> {
        let raw = self
            .module
            .read("ioctl_read_msr", &[AMD_PACKAGE_ENERGY])
            .ok()?;
        self.energy
            .power_w(raw as u32, self.joules_per_unit, Instant::now())
    }
}

/// Um registrador do processador. Nos testes, é um de mentira.
trait Registers {
    fn register(&self, address: u64) -> Result<u64>;
}

impl Registers for Module {
    fn register(&self, address: u64) -> Result<u64> {
        self.read("ioctl_read_msr", &[address])
    }
}

struct IntelReader<R> {
    registers: R,
    /// O processador informa quantos graus faltam para este limite.
    limit_c: f64,
    joules_per_unit: Option<f64>,
    energy: Energy,
}

impl<R: Registers> IntelReader<R> {
    fn new(registers: R, model: u8) -> Result<Self> {
        let limit = registers.register(INTEL_TEMPERATURE_TARGET)? >> 16 & 0xFF;
        // Sem um limite plausível, a conta daria uma temperatura inventada.
        anyhow::ensure!(
            (60..=125).contains(&limit),
            "limite de temperatura estranho"
        );
        let unit = registers.register(INTEL_POWER_UNIT).ok();
        Ok(Self {
            registers,
            limit_c: limit as f64,
            joules_per_unit: unit.map(|unit| intel_joules_per_unit(unit, model)),
            energy: Energy::default(),
        })
    }

    fn temperature_c(&self) -> Option<f64> {
        let raw = self.registers.register(INTEL_PACKAGE_THERMAL).ok()?;
        let temperature = self.limit_c - (raw >> 16 & 0x7F) as f64;
        (temperature > 0.0).then_some(temperature)
    }

    fn power_w(&mut self) -> Option<f64> {
        let raw = self.registers.register(INTEL_PACKAGE_ENERGY).ok()? as u32;
        // Parado em zero: este modelo não conta energia.
        (raw != 0).then_some(())?;
        self.energy
            .power_w(raw, self.joules_per_unit?, Instant::now())
    }
}

/// Os Atom antigos (Silvermont e Airmont) contam de outro jeito.
fn intel_joules_per_unit(register: u64, model: u8) -> f64 {
    if matches!(model, 0x37 | 0x4A | 0x4C | 0x4D | 0x5A | 0x5D) {
        1e-6 * 2f64.powi((register >> 8 & 0x1F) as i32)
    } else {
        joules_per_unit(register)
    }
}

/// O processador só conta a energia gasta. O consumo é a diferença entre duas leituras.
#[derive(Default)]
struct Energy(Option<(Instant, u32)>);

impl Energy {
    fn power_w(&mut self, energy: u32, joules_per_unit: f64, now: Instant) -> Option<f64> {
        let (before, last) = self.0.replace((now, energy))?;
        let seconds = now.duration_since(before).as_secs_f64();
        // O contador dá a volta quando enche.
        let watts = f64::from(energy.wrapping_sub(last)) * joules_per_unit / seconds;
        (seconds > 0.0 && watts <= POWER_MAX_W).then_some(watts)
    }
}

fn joules_per_unit(register: u64) -> f64 {
    0.5f64.powi((register >> 8 & 0x1F) as i32)
}

/// Temperatura de controle (Tctl). Alguns modelos usam uma escala deslocada em 49 °C.
fn tctl(register: u64) -> Option<f64> {
    let value = register >> 21 & 0x7FF;
    let shifted = register & 1 << 19 != 0 || register >> 16 & 0b11 == 0b11;
    (value != 0).then_some(value as f64 * 0.125 - if shifted { 49.0 } else { 0.0 })
}

/// Ryzens antigos informam um valor maior que a temperatura real, de propósito.
fn tctl_offset(name: &str) -> f64 {
    let is = |models: &[&str]| models.iter().any(|model| name.contains(model));
    if is(&["1600X", "1700X", "1800X"]) {
        -20.0
    } else if is(&["2700X"]) {
        -10.0
    } else if is(&["Threadripper 19", "Threadripper 29"]) {
        -27.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeCpu(Vec<(u64, u64)>);

    impl Registers for FakeCpu {
        fn register(&self, address: u64) -> Result<u64> {
            let found = self.0.iter().find(|(known, _)| *known == address);
            found
                .map(|(_, value)| *value)
                .ok_or_else(|| anyhow::anyhow!("sem este registrador"))
        }
    }

    #[test]
    fn intel_counts_down_from_its_limit() {
        let cpu = |thermal: u64| {
            let registers = vec![
                (INTEL_TEMPERATURE_TARGET, 100 << 16),
                (INTEL_PACKAGE_THERMAL, thermal),
            ];
            IntelReader::new(FakeCpu(registers), 0x9E).unwrap()
        };
        assert_eq!(cpu(45 << 16 | 0x8000_0000).temperature_c(), Some(55.0));
        assert_eq!(cpu(0).temperature_c(), Some(100.0));
        // Abaixo de zero é leitura errada.
        assert_eq!(cpu(127 << 16).temperature_c(), None);
        assert_eq!(cpu(0).limit_c, 100.0);
    }

    #[test]
    fn intel_without_a_plausible_limit_is_not_read() {
        for limit in [0, 40, 255] {
            let registers = vec![(INTEL_TEMPERATURE_TARGET, limit << 16)];
            assert!(IntelReader::new(FakeCpu(registers), 0x9E).is_err());
        }
        assert!(IntelReader::new(FakeCpu(vec![]), 0x9E).is_err());
    }

    #[test]
    fn intel_without_power_still_has_a_temperature() {
        let limit = (INTEL_TEMPERATURE_TARGET, 100 << 16);
        let thermal = (INTEL_PACKAGE_THERMAL, 60 << 16);
        let mut cpu = IntelReader::new(FakeCpu(vec![limit, thermal]), 0x9E).unwrap();
        assert_eq!(cpu.temperature_c(), Some(40.0));
        assert_eq!((cpu.power_w(), cpu.power_w()), (None, None));

        // Um contador parado em zero não vira 0 W.
        let registers = vec![
            limit,
            (INTEL_POWER_UNIT, 0xA0E03),
            (INTEL_PACKAGE_ENERGY, 0),
        ];
        let mut cpu = IntelReader::new(FakeCpu(registers), 0x9E).unwrap();
        assert_eq!((cpu.power_w(), cpu.power_w()), (None, None));
        assert_eq!(cpu.temperature_c(), None);
    }

    #[test]
    fn power_is_the_energy_between_two_readings() {
        let start = Instant::now();
        let after = |ms| start + std::time::Duration::from_millis(ms);
        let mut energy = Energy::default();
        assert_eq!(energy.power_w(u32::MAX - 99, 0.5, start), None);
        // O contador deu a volta.
        assert_eq!(energy.power_w(100, 0.5, after(1000)), Some(100.0));
        assert_eq!(energy.power_w(100, 0.5, after(1000)), None);
        assert_eq!(energy.power_w(100_000, 0.5, after(2000)), None);
    }

    #[test]
    fn only_known_processors_are_read() {
        let intel = "GenuineIntel";
        assert_eq!(known_cpu("AuthenticAMD", 0x19, 0x21, false), Some(Cpu::Amd));
        assert_eq!(known_cpu("AuthenticAMD", 0x15, 0x02, true), None);
        assert_eq!(
            known_cpu(intel, 6, 0x9E, true),
            Some(Cpu::Intel { model: 0x9E })
        );
        assert_eq!(known_cpu(intel, 6, 0x17, false), None);
        assert_eq!(known_cpu(intel, 15, 4, true), None);
        assert_eq!(known_cpu("Outro", 6, 0x9E, true), None);
    }

    #[test]
    fn temperature_scales() {
        assert_eq!(tctl(400 << 21), Some(50.0));
        assert_eq!(tctl(792 << 21 | 1 << 19), Some(50.0));
        assert_eq!(tctl(792 << 21 | 0b11 << 16), Some(50.0));
        assert_eq!(tctl(0), None);
    }

    #[test]
    fn energy_unit_comes_from_bits_8_to_12() {
        assert_eq!(joules_per_unit(0xA1003), 1.0 / 65536.0);
        assert_eq!(intel_joules_per_unit(0xA0E03, 0x9E), 1.0 / 16384.0);
        assert_eq!(intel_joules_per_unit(0x505, 0x37), 32e-6);
    }

    #[test]
    fn only_old_models_have_an_offset() {
        assert_eq!(tctl_offset("AMD Ryzen 5 5600 6-Core Processor"), 0.0);
        assert_eq!(tctl_offset("AMD Ryzen 7 2700X Eight-Core Processor"), -10.0);
    }

    #[test]
    fn limit_is_the_one_of_the_exact_model() {
        assert_eq!(limit_of("AMD Ryzen 5 5600 6-Core Processor"), Some(90.0));
        assert_eq!(limit_of("AMD Ryzen 5 5600X 6-Core Processor"), Some(95.0));
        assert_eq!(limit_of("AMD Ryzen 7 7800X3D 8-Core Processor"), Some(89.0));
        assert_eq!(
            limit_of("AMD Ryzen 7 PRO 5850U with Radeon Graphics"),
            Some(105.0)
        );
        assert_eq!(limit_of("AMD Ryzen 9 1234Z 12-Core Processor"), None);
        assert_eq!(limit_of("Intel(R) Core(TM) i7-9700K"), None);
    }

    /// Sem o driver ou sem admin, o motivo aparece e nenhum valor é inventado.
    #[test]
    fn real_driver_gives_a_plausible_value_or_a_reason() {
        let mut driver = CpuDriver::open();
        let first = driver.temperature_c();
        assert_eq!(driver.power_w(), None);
        std::thread::sleep(std::time::Duration::from_millis(500));
        let power = driver.power_w();
        if driver.state() == CpuDriverState::Ready {
            assert!((10.0..110.0).contains(&first.unwrap()));
            assert!((1.0..500.0).contains(&power.unwrap()));
        } else {
            assert_eq!((first, power), (None, None));
        }
    }
}
