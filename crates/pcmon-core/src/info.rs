//! Informações fixas do PC: CPUID, SMBIOS (via WMI) e NVML.

use raw_cpuid::CpuId;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use wmi::WMIConnection;

use crate::gpu::GpuReader;
use crate::model::{BiosInfo, BoardInfo, CpuInfo, DiskInfo, MemoryModule, SystemInfo};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WmiCpu {
    number_of_cores: Option<u32>,
    number_of_logical_processors: Option<u32>,
    max_clock_speed: Option<u32>,
    socket_designation: Option<String>,
    #[serde(rename = "L2CacheSize")]
    l2: Option<u32>,
    #[serde(rename = "L3CacheSize")]
    l3: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WmiBoard {
    manufacturer: Option<String>,
    product: Option<String>,
    version: Option<String>,
}

#[derive(Deserialize)]
struct WmiBios {
    #[serde(rename = "Manufacturer")]
    manufacturer: Option<String>,
    #[serde(rename = "SMBIOSBIOSVersion")]
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WmiMemory {
    device_locator: Option<String>,
    manufacturer: Option<String>,
    part_number: Option<String>,
    capacity: Option<u64>,
    configured_clock_speed: Option<u32>,
    speed: Option<u32>,
    configured_voltage: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct WmiDisk {
    device_id: Option<String>,
    friendly_name: Option<String>,
    size: Option<u64>,
    bus_type: Option<u16>,
    media_type: Option<u16>,
}

/// Pode levar alguns segundos: chame fora da thread da interface.
pub fn read_system_info() -> SystemInfo {
    let mut info = SystemInfo {
        os: sysinfo::System::long_os_version().ok(),
        cpu: cpuid(),
        gpus: GpuReader::new().info(),
        ..Default::default()
    };
    let warnings = &mut info.warnings;

    match WMIConnection::new() {
        Ok(wmi) => {
            if let Some(cpu) = query::<WmiCpu>(
                &wmi,
                "SELECT NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, \
                 SocketDesignation, L2CacheSize, L3CacheSize FROM Win32_Processor",
                warnings,
            )
            .into_iter()
            .next()
            {
                info.cpu.cores = cpu.number_of_cores;
                info.cpu.threads = cpu.number_of_logical_processors;
                info.cpu.base_clock_mhz = cpu.max_clock_speed;
                info.cpu.socket = clean(cpu.socket_designation);
                info.cpu.l2_kb = cpu.l2;
                info.cpu.l3_kb = cpu.l3;
            }
            info.board = query::<WmiBoard>(
                &wmi,
                "SELECT Manufacturer, Product, Version FROM Win32_BaseBoard",
                warnings,
            )
            .into_iter()
            .next()
            .map(|b| BoardInfo {
                manufacturer: clean(b.manufacturer),
                product: clean(b.product),
                version: clean(b.version),
            });
            info.bios = query::<WmiBios>(
                &wmi,
                "SELECT Manufacturer, SMBIOSBIOSVersion FROM Win32_BIOS",
                warnings,
            )
            .into_iter()
            .next()
            .map(|b| BiosInfo {
                manufacturer: clean(b.manufacturer),
                version: clean(b.version),
            });
            info.memory_modules = query::<WmiMemory>(
                &wmi,
                "SELECT DeviceLocator, Manufacturer, PartNumber, Capacity, Speed, \
                 ConfiguredClockSpeed, ConfiguredVoltage FROM Win32_PhysicalMemory",
                warnings,
            )
            .into_iter()
            .map(|m| MemoryModule {
                rated_speed: rated_speed(m.speed, m.part_number.as_deref()),
                slot: clean(m.device_locator),
                manufacturer: clean(m.manufacturer),
                part_number: clean(m.part_number),
                capacity_bytes: m.capacity,
                configured_speed: m.configured_clock_speed,
                voltage_mv: m.configured_voltage,
            })
            .collect();
        }
        Err(error) => warnings.push(format!("WMI: {error}")),
    }

    match WMIConnection::with_namespace_path(r"ROOT\Microsoft\Windows\Storage") {
        Ok(wmi) => {
            info.disks = query::<WmiDisk>(
                &wmi,
                "SELECT DeviceId, FriendlyName, Size, BusType, MediaType FROM MSFT_PhysicalDisk",
                warnings,
            )
            .into_iter()
            .map(|d| DiskInfo {
                number: d.device_id.and_then(|id| id.trim().parse().ok()),
                model: clean(d.friendly_name),
                size_bytes: d.size,
                bus: d.bus_type.and_then(bus_name).map(Into::into),
                kind: d.media_type.and_then(media_name).map(Into::into),
            })
            .collect();
        }
        Err(error) => warnings.push(format!("WMI (discos): {error}")),
    }
    info
}

fn query<T: DeserializeOwned>(
    wmi: &WMIConnection,
    wql: &str,
    warnings: &mut Vec<String>,
) -> Vec<T> {
    wmi.raw_query(wql).unwrap_or_else(|error| {
        warnings.push(format!("{wql}: {error}"));
        Vec::new()
    })
}

fn clean(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// Códigos de `MSFT_PhysicalDisk.BusType`.
fn bus_name(code: u16) -> Option<&'static str> {
    match code {
        7 => Some("USB"),
        8 => Some("RAID"),
        11 => Some("SATA"),
        17 => Some("NVMe"),
        _ => None,
    }
}

/// Códigos de `MSFT_PhysicalDisk.MediaType`.
fn media_name(code: u16) -> Option<&'static str> {
    match code {
        3 => Some("HDD"),
        4 => Some("SSD"),
        _ => None,
    }
}

fn cpuid() -> CpuInfo {
    let cpuid = CpuId::new();
    let mut info = CpuInfo {
        name: clean(
            cpuid
                .get_processor_brand_string()
                .map(|b| b.as_str().to_owned()),
        ),
        vendor: cpuid.get_vendor_info().map(|v| v.as_str().to_owned()),
        ..Default::default()
    };
    let mut add = |supported: bool, name: &str| {
        if supported {
            info.instructions.push(name.to_owned());
        }
    };
    if let Some(f) = cpuid.get_feature_info() {
        add(f.has_sse(), "SSE");
        add(f.has_sse2(), "SSE2");
        add(f.has_sse3(), "SSE3");
        add(f.has_ssse3(), "SSSE3");
        add(f.has_sse41(), "SSE4.1");
        add(f.has_sse42(), "SSE4.2");
        add(f.has_aesni(), "AES");
        add(f.has_avx(), "AVX");
        add(f.has_fma(), "FMA3");
    }
    if let Some(f) = cpuid.get_extended_feature_info() {
        add(f.has_avx2(), "AVX2");
        add(f.has_avx512f(), "AVX-512F");
        add(f.has_sha(), "SHA");
    }
    if let Some(f) = cpuid.get_feature_info() {
        info.family = Some(f.family_id());
        info.model = Some(f.model_id());
        info.stepping = Some(f.stepping_id());
    }
    info
}

/// O "Speed" da SMBIOS é a maior velocidade do pente, em MT/s. Com o perfil do kit desligado,
/// muitas placas-mãe põem ali a velocidade básica. A G.Skill documenta a do kit no código da peça:
/// F4-3200C16, F5-6000J3038. Das outras marcas, falta fonte para ler o código.
fn rated_speed(speed: Option<u32>, part_number: Option<&str>) -> Option<u32> {
    let kit = part_number.and_then(|part| {
        let part = part.trim();
        let rest = part.strip_prefix("F4-").or(part.strip_prefix("F5-"))?;
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        (digits == 4).then(|| rest[..4].parse().ok())?
    });
    // 0 e 65535: a placa-mãe não sabe.
    speed.filter(|s| (1..65_535).contains(s)).max(kit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rated_speed_comes_from_the_board_or_the_gskill_code() {
        assert_eq!(
            rated_speed(Some(2133), Some("F4-3200C16-8GVKB ")),
            Some(3200)
        );
        assert_eq!(
            rated_speed(Some(4800), Some("F5-6000J3038F16G")),
            Some(6000)
        );
        assert_eq!(
            rated_speed(Some(3200), Some("CMK8GX4M1E3200C16")),
            Some(3200)
        );
        assert_eq!(rated_speed(Some(2133), Some("F4-19200C15")), Some(2133));
        assert_eq!(rated_speed(Some(0), Some("F4-32")), None);
        assert_eq!(rated_speed(None, None), None);
    }

    #[test]
    fn blank_text_is_no_reading() {
        assert_eq!(clean(Some("  ".into())), None);
        assert_eq!(clean(Some(" CMK8 ".into())), Some("CMK8".into()));
    }

    /// Lê este PC de verdade.
    #[test]
    fn real_info_has_no_warnings() {
        let info = read_system_info();
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
        assert!(info.cpu.name.is_some() && info.board.is_some());
        assert!(!info.disks.is_empty());
    }
}
