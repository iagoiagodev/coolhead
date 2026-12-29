// Espelho de crates/pcmon-core/src/model.rs. `null` significa "sem leitura".
type Reading = number | null;
type Text = string | null;

export type GpuVendor = "nvidia" | "amd" | "intel" | "other";

export interface Snapshot {
  timestamp_ms: number;
  cpu: {
    usage_pct: Reading;
    clock_mhz: Reading;
    threads: { index: number; usage_pct: Reading; clock_mhz: Reading }[];
    temperature_c: Reading;
    /** O que a AMD publica para este modelo, ou o que o processador Intel informa. */
    temperature_max_c: Reading;
    power_w: Reading;
    driver: "ready" | "not_installed" | "needs_service" | "unsupported_cpu" | "failed";
  };
  memory: { total_bytes: number; used_bytes: number; available_bytes: number };
  /** A principal vem primeiro. */
  gpus: {
    id: string;
    vendor: GpuVendor;
    /** `windows`: o driver do fabricante não respondeu, só há uso e memória. */
    source: "driver" | "windows";
    /** A que vem dentro do processador. */
    integrated: boolean | null;
    name: string;
    usage_pct: Reading;
    temperature_c: Reading;
    /** Limite informado pela própria placa. Ao chegar nele, ela reduz a velocidade. */
    temperature_max_c: Reading;
    core_clock_mhz: Reading;
    memory_clock_mhz: Reading;
    vram_used_bytes: Reading;
    vram_total_bytes: Reading;
    fan_pct: Reading;
    fan_rpm: Reading;
    power_w: Reading;
    power_limit_w: Reading;
  }[];
  disks: {
    name: string;
    active_pct: Reading;
    read_bytes_per_s: Reading;
    write_bytes_per_s: Reading;
    /** null até a primeira resposta do disco. */
    health: DiskHealth | null;
  }[];
  networks: { name: string; received_bytes_per_s: Reading; sent_bytes_per_s: Reading }[];
  board: BoardSample;
  fps_state: "off" | "ready" | "needs_permission" | "failed";
  /** null também quando nenhum programa está desenhando quadros. */
  fps: {
    app: string;
    pid: number;
    fps: number;
    frame_time_ms: number;
    low_1pct_fps: Reading;
  } | null;
}

/** O chip de sensores da placa-mãe. Os nomes já vêm prontos, e são genéricos. */
export interface BoardSample {
  state:
    | "ready"
    | "not_installed"
    | "needs_service"
    | "portable"
    | "unknown_chip"
    | "locked"
    | "failed";
  chip: Text;
  temperatures: BoardReading[];
  /** Em RPM. */
  fans: BoardReading[];
  voltages: BoardReading[];
}
export interface BoardReading {
  name: string;
  value: Reading;
}

export interface DiskHealth {
  state: "ready" | "needs_service" | "not_reported" | "asleep" | "failed";
  temperature_c: Reading;
  /** Pode passar de 100. */
  used_pct: Reading;
  spare_pct: Reading;
  power_on_hours: Reading;
  written_bytes: Reading;
  /** O disco avisou que pode falhar. */
  failing: boolean | null;
}

export interface SystemInfo {
  os: Text;
  cpu: {
    name: Text;
    vendor: Text;
    family: Reading;
    model: Reading;
    stepping: Reading;
    cores: Reading;
    threads: Reading;
    base_clock_mhz: Reading;
    socket: Text;
    l2_kb: Reading;
    l3_kb: Reading;
    instructions: string[];
  };
  board: { manufacturer: Text; product: Text; version: Text } | null;
  bios: { manufacturer: Text; version: Text } | null;
  memory_modules: {
    slot: Text;
    manufacturer: Text;
    part_number: Text;
    capacity_bytes: Reading;
    configured_speed: Reading;
    rated_speed: Reading;
    voltage_mv: Reading;
  }[];
  gpus: {
    id: string;
    vendor: GpuVendor;
    integrated: boolean | null;
    name: Text;
    driver: Text;
    vbios: Text;
    cores: Reading;
    vram_bytes: Reading;
    memory_bus_bits: Reading;
  }[];
  /** `number` é o mesmo que começa o nome do disco em `Snapshot`. */
  disks: { number: Reading; model: Text; size_bytes: Reading; bus: Text; kind: Text }[];
  warnings: string[];
}
