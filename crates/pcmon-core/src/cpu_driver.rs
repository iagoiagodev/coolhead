//! Temperatura e consumo de processadores AMD Ryzen, pelo driver PawnIO.
//!
//! O app só conversa com o driver por device IO control e só lê. O módulo
//! `AMDFamily17.bin` é o oficial, assinado pelo autor do PawnIO (ver `pawnio/ORIGEM.md`).

use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Instant;

use anyhow::{Result, ensure};
use raw_cpuid::CpuId;
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::w;

use crate::model::CpuDriverState;

/// Uma linha por limite: a temperatura e os modelos.
const LIMITS: &str = include_str!("cpu_limits.txt");
const DEVICE: &str = r"\\?\GLOBALROOT\Device\PawnIO";
const MODULE: &[u8] = include_bytes!("../pawnio/AMDFamily17.bin");

const IOCTL_LOAD_BINARY: u32 = ioctl(0x821);
const IOCTL_EXECUTE: u32 = ioctl(0x841);
/// O nome da função ocupa um campo fixo antes dos parâmetros.
const NAME_BYTES: usize = 32;

const MSR_POWER_UNIT: u64 = 0xC001_0299;
const MSR_PACKAGE_ENERGY: u64 = 0xC001_029B;
const SMN_TEMPERATURE: u64 = 0x0005_9800;

/// `CTL_CODE` do Windows com METHOD_BUFFERED e FILE_ANY_ACCESS.
const fn ioctl(function: u32) -> u32 {
    (41394 << 16) | (function << 2)
}

pub struct CpuDriver {
    state: CpuDriverState,
    reader: Option<AmdReader>,
}

impl CpuDriver {
    pub fn open() -> Self {
        if !is_supported_cpu() {
            return Self::without_reader(CpuDriverState::UnsupportedCpu);
        }
        let device = match OpenOptions::new().read(true).write(true).open(DEVICE) {
            Ok(device) => device,
            Err(error) => {
                return Self::without_reader(match error.kind() {
                    ErrorKind::NotFound => CpuDriverState::NotInstalled,
                    ErrorKind::PermissionDenied => CpuDriverState::NeedsService,
                    _ => CpuDriverState::Failed,
                });
            }
        };
        match AmdReader::new(device, tctl_offset(&cpu_name())) {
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
        self.reader.as_ref()?.temperature_c()
    }

    /// Média desde a leitura anterior. A primeira chamada não tem com o que comparar.
    pub fn power_w(&mut self) -> Option<f64> {
        self.reader.as_mut()?.power_w()
    }
}

/// AMD Ryzen e parentes, os que o módulo do PawnIO sabe ler. Nos outros, o PawnIO não serve.
pub fn is_supported_cpu() -> bool {
    let cpuid = CpuId::new();
    let amd = cpuid
        .get_vendor_info()
        .is_some_and(|v| v.as_str() == "AuthenticAMD");
    let family = cpuid.get_feature_info().map_or(0, |f| f.family_id());
    amd && (0x17..=0x1A).contains(&family)
}

fn cpu_name() -> String {
    CpuId::new()
        .get_processor_brand_string()
        .map_or_else(String::new, |brand| brand.as_str().to_string())
}

/// Temperatura máxima deste processador, segundo a AMD.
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
    device: File,
    pci: PciLock,
    offset: f64,
    joules_per_unit: f64,
    last_energy: Option<(Instant, u32)>,
}

impl AmdReader {
    fn new(device: File, offset: f64) -> Result<Self> {
        control(&device, IOCTL_LOAD_BINARY, MODULE, &mut [])?;
        let unit = read(&device, "ioctl_read_msr", MSR_POWER_UNIT)?;
        Ok(Self {
            device,
            pci: PciLock::new()?,
            offset,
            joules_per_unit: joules_per_unit(unit),
            last_energy: None,
        })
    }

    fn temperature_c(&self) -> Option<f64> {
        let raw = self
            .pci
            .with(|| read(&self.device, "ioctl_read_smn", SMN_TEMPERATURE))?
            .ok()?;
        Some(tctl(raw)? + self.offset)
    }

    fn power_w(&mut self) -> Option<f64> {
        let energy = read(&self.device, "ioctl_read_msr", MSR_PACKAGE_ENERGY).ok()? as u32;
        let now = Instant::now();
        let (before, last) = self.last_energy.replace((now, energy))?;
        let seconds = now.duration_since(before).as_secs_f64();
        (seconds > 0.0)
            .then(|| f64::from(energy.wrapping_sub(last)) * self.joules_per_unit / seconds)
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

fn read(device: &File, function: &str, address: u64) -> Result<u64> {
    let mut output = [0; 8];
    let written = control(
        device,
        IOCTL_EXECUTE,
        &request(function, address),
        &mut output,
    )?;
    ensure!(written == output.len(), "resposta incompleta do driver");
    Ok(u64::from_le_bytes(output))
}

fn request(function: &str, address: u64) -> [u8; NAME_BYTES + 8] {
    let mut input = [0; NAME_BYTES + 8];
    input[..function.len()].copy_from_slice(function.as_bytes());
    input[NAME_BYTES..].copy_from_slice(&address.to_le_bytes());
    input
}

fn control(device: &File, code: u32, input: &[u8], output: &mut [u8]) -> Result<usize> {
    let mut written = 0;
    // SAFETY: os ponteiros e tamanhos vêm das próprias fatias, que vivem durante a
    // chamada, e o arquivo foi aberto em modo síncrono.
    unsafe {
        DeviceIoControl(
            HANDLE(device.as_raw_handle()),
            code,
            Some(input.as_ptr().cast()),
            input.len() as u32,
            (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
            output.len() as u32,
            Some(&mut written),
            None,
        )?;
    }
    Ok(written as usize)
}

/// Trava combinada entre programas de monitoramento (HWMonitor, HWiNFO...), para que dois
/// não usem o barramento PCI ao mesmo tempo e troquem as leituras.
struct PciLock(OwnedHandle);

impl PciLock {
    fn new() -> Result<Self> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `descriptor` é alocado pelo Windows, usado só na criação e liberado em
        // seguida. O handle devolvido é novo e só nosso.
        unsafe {
            // Aberta a todos, como fazem os outros programas que usam esta trava.
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:(A;;GA;;;WD)"),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            let mutex = CreateMutexW(Some(&attributes), false, w!(r"Global\Access_PCI"));
            LocalFree(Some(HLOCAL(descriptor.0)));
            Ok(Self(OwnedHandle::from_raw_handle(mutex?.0)))
        }
    }

    /// `None` se outro programa segurar a trava por muito tempo.
    fn with<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        let mutex = HANDLE(self.0.as_raw_handle());
        // SAFETY: o handle vive enquanto `self` existir.
        let wait = unsafe { WaitForSingleObject(mutex, 50) };
        if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
            return None;
        }
        let result = action();
        // SAFETY: esta mesma thread acabou de obter a trava.
        let _ = unsafe { ReleaseMutex(mutex) };
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_codes_match_the_driver_header() {
        assert_eq!(IOCTL_LOAD_BINARY, 0xA1B2_2084);
        assert_eq!(IOCTL_EXECUTE, 0xA1B2_2104);
    }

    #[test]
    fn request_has_padded_name_then_address() {
        let bytes = request("ioctl_read_smn", SMN_TEMPERATURE);
        assert_eq!(&bytes[..15], b"ioctl_read_smn\0");
        assert_eq!(bytes[32..], [0x00, 0x98, 0x05, 0, 0, 0, 0, 0]);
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
