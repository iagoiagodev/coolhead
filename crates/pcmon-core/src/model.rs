//! Formato dos dados entregues à interface. Espelhado em `app/src/types.ts`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub timestamp_ms: u64,
    pub cpu: CpuSample,
    pub memory: MemorySample,
    /// A principal vem primeiro.
    pub gpus: Vec<GpuSample>,
    pub disks: Vec<DiskSample>,
    pub networks: Vec<NetworkSample>,
    pub board: BoardSample,
    pub fps_state: FpsState,
    /// `None` também quando nenhum programa está desenhando quadros.
    pub fps: Option<FpsSample>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CpuSample {
    pub usage_pct: Option<f64>,
    pub clock_mhz: Option<f64>,
    pub threads: Vec<ThreadSample>,
    /// Vem do driver PawnIO, assim como o consumo. `driver` diz o motivo quando falta.
    pub temperature_c: Option<f64>,
    /// Limite que a AMD publica para este modelo, ou que o processador Intel informa. `None` quando
    /// ninguém diz.
    pub temperature_max_c: Option<f64>,
    pub power_w: Option<f64>,
    pub driver: CpuDriverState,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuDriverState {
    Ready,
    #[default]
    NotInstalled,
    /// O driver só aceita administradores e o serviço do Coolhead ainda não está ligado.
    NeedsService,
    /// Nem AMD Ryzen, nem Intel com sensor do processador inteiro.
    UnsupportedCpu,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FpsState {
    #[default]
    Off,
    Ready,
    NeedsPermission,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FpsSample {
    pub app: String,
    pub pid: u32,
    /// Média do último segundo.
    pub fps: f64,
    pub frame_time_ms: f64,
    /// Média do 1% de quadros mais lentos nos últimos 30 s.
    pub low_1pct_fps: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSample {
    pub index: u32,
    pub usage_pct: Option<f64>,
    pub clock_mhz: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MemorySample {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    #[default]
    Other,
}

/// De onde vieram os números da placa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuSource {
    /// A biblioteca oficial do fabricante, que vem com o driver.
    Driver,
    /// Só o Windows respondeu: não há temperatura, consumo, velocidade nem ventoinha.
    #[default]
    Windows,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GpuSample {
    /// Não muda quando o PC reinicia. O mesmo em [`GpuInfo`].
    pub id: String,
    pub vendor: GpuVendor,
    pub source: GpuSource,
    /// A que vem dentro do processador. `None` quando ninguém informa.
    pub integrated: Option<bool>,
    pub name: String,
    pub usage_pct: Option<f64>,
    pub temperature_c: Option<f64>,
    /// Limite informado pela própria placa. Ao chegar nele, ela reduz a velocidade.
    pub temperature_max_c: Option<f64>,
    pub core_clock_mhz: Option<f64>,
    pub memory_clock_mhz: Option<f64>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
    pub fan_pct: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub power_w: Option<f64>,
    pub power_limit_w: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskSample {
    /// Nome dado pelo Windows, por exemplo `0 C:`.
    pub name: String,
    pub active_pct: Option<f64>,
    pub read_bytes_per_s: Option<f64>,
    pub write_bytes_per_s: Option<f64>,
    /// `None` até a primeira resposta do disco.
    pub health: Option<DiskHealth>,
}

/// O que o próprio disco conta sobre ele. `state` diz o motivo quando falta.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DiskHealth {
    pub state: DiskHealthState,
    pub temperature_c: Option<f64>,
    /// Quanto da vida prevista já foi usada. Pode passar de 100.
    pub used_pct: Option<f64>,
    pub spare_pct: Option<f64>,
    pub power_on_hours: Option<u64>,
    pub written_bytes: Option<u64>,
    /// O disco avisou que pode falhar.
    pub failing: Option<bool>,
}

impl DiskHealth {
    pub(crate) fn without(state: DiskHealthState) -> Self {
        Self {
            state,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskHealthState {
    Ready,
    /// Só o serviço do Coolhead consegue perguntar.
    #[default]
    NeedsService,
    /// O disco, ou o adaptador dele, não informa.
    NotReported,
    /// Desligado para poupar energia. Perguntar o acordaria.
    Asleep,
    Failed,
}

/// O chip de sensores da placa-mãe. `state` diz o motivo quando falta.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardSample {
    pub state: BoardState,
    pub chip: Option<String>,
    /// Só as entradas que respondem algo plausível. O chip não sabe o que está ligado em cada uma.
    pub temperatures: Vec<BoardReading>,
    /// Em RPM. Só as que já giraram.
    pub fans: Vec<BoardReading>,
    /// Só as que têm um divisor conhecido, dentro do próprio chip.
    pub voltages: Vec<BoardReading>,
}

impl BoardSample {
    pub(crate) fn without(state: BoardState) -> Self {
        Self {
            state,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardReading {
    pub name: String,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardState {
    Ready,
    NotInstalled,
    /// Só o serviço do Coolhead consegue ler.
    #[default]
    NeedsService,
    /// Notebook ou tablet.
    Portable,
    UnknownChip,
    /// A placa-mãe travou o chip, e o Coolhead não destrava.
    Locked,
    /// Também um motivo que só um serviço mais novo conhece.
    #[serde(other)]
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkSample {
    pub name: String,
    pub received_bytes_per_s: Option<f64>,
    pub sent_bytes_per_s: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SystemInfo {
    pub os: Option<String>,
    pub cpu: CpuInfo,
    pub board: Option<BoardInfo>,
    pub bios: Option<BiosInfo>,
    pub memory_modules: Vec<MemoryModule>,
    /// Na mesma ordem de [`Snapshot::gpus`].
    pub gpus: Vec<GpuInfo>,
    pub disks: Vec<DiskInfo>,
    /// Partes que não puderam ser lidas, com o motivo.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CpuInfo {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub family: Option<u8>,
    pub model: Option<u8>,
    pub stepping: Option<u8>,
    pub cores: Option<u32>,
    pub threads: Option<u32>,
    pub base_clock_mhz: Option<u32>,
    pub socket: Option<String>,
    pub l2_kb: Option<u32>,
    pub l3_kb: Option<u32>,
    pub instructions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoardInfo {
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BiosInfo {
    pub manufacturer: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryModule {
    pub slot: Option<String>,
    pub manufacturer: Option<String>,
    pub part_number: Option<String>,
    pub capacity_bytes: Option<u64>,
    /// Velocidade em uso, em MT/s.
    pub configured_speed: Option<u32>,
    /// A maior que o pente anuncia, em MT/s.
    pub rated_speed: Option<u32>,
    pub voltage_mv: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GpuInfo {
    pub id: String,
    pub vendor: GpuVendor,
    pub integrated: Option<bool>,
    pub name: Option<String>,
    pub driver: Option<String>,
    pub vbios: Option<String>,
    pub cores: Option<u32>,
    pub vram_bytes: Option<u64>,
    pub memory_bus_bits: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskInfo {
    /// O mesmo número que começa o nome em [`DiskSample`].
    pub number: Option<u32>,
    pub model: Option<String>,
    pub size_bytes: Option<u64>,
    /// NVMe, SATA, USB...
    pub bus: Option<String>,
    /// SSD ou HDD.
    pub kind: Option<String>,
}
