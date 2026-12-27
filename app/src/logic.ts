// Regras do que a tela diz. Sem React, para dar para testar.
import type { Snapshot } from "./types";

export type Reading = number | null;

export interface Point {
  t: number;
  gpuTemp: Reading;
  gpuUse: Reading;
  cpuUse: Reading;
  memUse: Reading;
}

export type Unit = "temp" | "pct" | "watts" | "gb" | "mhz" | "fps" | "ms" | "mbs";
export interface Row {
  id: string;
  label: string;
  unit: Unit;
  value: Reading;
  /** Por que não há leitura, quando o app sabe. */
  reason?: string;
}
export interface Group {
  title: string;
  rows: Row[];
}
export type Ranges = Record<string, { min: number; max: number }>;

export const HOUR = 3_600_000;
/** O resumo usa a média dos últimos segundos, para não piscar entre um estado e outro. */
const AVERAGE_MS = 10_000;
const LOW_HEADROOM = 20;
const PLAY_HEADROOM = 40;
/** Só para placas que não informam o próprio limite. */
const FALLBACK_MAX_C = 87;

const CPU_REASON = {
  ready: undefined,
  not_installed: "falta o driver",
  needs_admin: "abra como admin",
  unsupported_cpu: "sem suporte ainda",
  failed: "driver sem resposta",
};
const FPS_REASON = {
  off: "desligado",
  ready: "nenhum jogo aberto",
  needs_permission: "abra como admin",
  failed: "o medidor parou",
};

const gb = (bytes: Reading) => (bytes == null ? null : bytes / 1024 ** 3);
const mb = (bytes: Reading) => (bytes == null ? null : bytes / 1024 ** 2);

const known = (values: Reading[]) => values.filter((value) => value != null);
const sum = (values: Reading[]) => {
  const read = known(values);
  return read.length ? read.reduce((a, b) => a + b, 0) : null;
};
const highest = (values: Reading[]) => {
  const read = known(values);
  return read.length ? Math.max(...read) : null;
};
const average = (values: Reading[]) => {
  const total = sum(values);
  return total == null ? null : total / known(values).length;
};

/** A placa principal: a primeira que informa temperatura. */
export const mainGpu = (data: Snapshot) =>
  data.gpus.find((gpu) => gpu.temperature_c != null) ?? data.gpus[0];

export const busiestDisk = (data: Snapshot) => highest(data.disks.map((d) => d.active_pct));

export function toPoint(data: Snapshot): Point {
  const gpu = mainGpu(data);
  const { used_bytes, total_bytes } = data.memory;
  return {
    t: data.timestamp_ms,
    gpuTemp: gpu?.temperature_c ?? null,
    gpuUse: gpu?.usage_pct ?? null,
    cpuUse: data.cpu.usage_pct,
    memUse: total_bytes ? (used_bytes / total_bytes) * 100 : null,
  };
}

/** `0 C:` vira `C:`; um disco sem letra vira `Disco 2`. */
export function diskLabel(name: string) {
  const [number, ...letters] = name.split(" ");
  return letters.length ? letters.join(" ") : `Disco ${number}`;
}

export function readings(data: Snapshot): Group[] {
  const gpu = mainGpu(data);
  const cpuReason = CPU_REASON[data.cpu.driver];
  const fpsReason = FPS_REASON[data.fps_state];
  return [
    {
      title: "Placa de vídeo",
      rows: [
        { id: "gpu.temp", label: "Temperatura", unit: "temp", value: gpu?.temperature_c ?? null },
        { id: "gpu.use", label: "Uso", unit: "pct", value: gpu?.usage_pct ?? null },
        { id: "gpu.power", label: "Consumo", unit: "watts", value: gpu?.power_w ?? null },
        { id: "gpu.vram", label: "Memória", unit: "gb", value: gb(gpu?.vram_used_bytes ?? null) },
        { id: "gpu.clock", label: "Velocidade", unit: "mhz", value: gpu?.core_clock_mhz ?? null },
        { id: "gpu.fan", label: "Ventoinha", unit: "pct", value: gpu?.fan_pct ?? null },
      ],
    },
    {
      title: "Processador",
      rows: [
        { id: "cpu.use", label: "Uso", unit: "pct", value: data.cpu.usage_pct },
        {
          id: "cpu.temp",
          label: "Temperatura",
          unit: "temp",
          value: data.cpu.temperature_c,
          reason: cpuReason,
        },
        {
          id: "cpu.power",
          label: "Consumo",
          unit: "watts",
          value: data.cpu.power_w,
          reason: cpuReason,
        },
        { id: "cpu.clock", label: "Velocidade", unit: "mhz", value: data.cpu.clock_mhz },
      ],
    },
    {
      title: "Memória",
      rows: [{ id: "mem.used", label: "Em uso", unit: "gb", value: gb(data.memory.used_bytes) }],
    },
    {
      title: "Jogo",
      rows: [
        { id: "fps", label: "FPS", unit: "fps", value: data.fps?.fps ?? null, reason: fpsReason },
        {
          id: "fps.low",
          label: "FPS nos piores 1%",
          unit: "fps",
          value: data.fps?.low_1pct_fps ?? null,
          reason: data.fps ? "medindo" : fpsReason,
        },
        {
          id: "fps.time",
          label: "Tempo por quadro",
          unit: "ms",
          value: data.fps?.frame_time_ms ?? null,
          reason: fpsReason,
        },
      ],
    },
    {
      title: "Discos",
      rows: [
        ...data.disks.map(
          (disk): Row => ({
            id: `disk.${disk.name}`,
            label: `Uso ${diskLabel(disk.name)}`,
            unit: "pct",
            value: disk.active_pct,
          }),
        ),
        {
          id: "disk.read",
          label: "Leitura",
          unit: "mbs",
          value: mb(sum(data.disks.map((d) => d.read_bytes_per_s))),
        },
        {
          id: "disk.write",
          label: "Gravação",
          unit: "mbs",
          value: mb(sum(data.disks.map((d) => d.write_bytes_per_s))),
        },
      ],
    },
    {
      title: "Rede",
      rows: [
        {
          id: "net.down",
          label: "Download",
          unit: "mbs",
          value: mb(sum(data.networks.map((n) => n.received_bytes_per_s))),
        },
        {
          id: "net.up",
          label: "Upload",
          unit: "mbs",
          value: mb(sum(data.networks.map((n) => n.sent_bytes_per_s))),
        },
      ],
    },
  ];
}

export function widen(ranges: Ranges, groups: Group[]): Ranges {
  const next = { ...ranges };
  for (const { id, value } of groups.flatMap((group) => group.rows)) {
    if (value == null) continue;
    const old = next[id];
    next[id] = old
      ? { min: Math.min(old.min, value), max: Math.max(old.max, value) }
      : { min: value, max: value };
  }
  return next;
}

const SUFFIX: Record<Unit, string> = {
  temp: "",
  pct: "%",
  watts: " W",
  gb: " GB",
  mhz: " MHz",
  fps: "",
  ms: " ms",
  mbs: " MB/s",
};
const DECIMALS: Partial<Record<Unit, number>> = { gb: 1, ms: 1, mbs: 1 };

export const degrees = (celsius: number, fahrenheit: boolean) =>
  Math.round(fahrenheit ? celsius * 1.8 + 32 : celsius);

/** Número em português. Sem leitura vira travessão, nunca zero. */
export function format(value: Reading | undefined, unit: Unit, fahrenheit = false, bare = false) {
  if (value == null) return "—";
  if (unit === "temp") {
    return `${degrees(value, fahrenheit)}${bare ? "" : fahrenheit ? " °F" : " °C"}`;
  }
  const digits = DECIMALS[unit] ?? 0;
  const number = value.toLocaleString("pt-BR", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
    useGrouping: false,
  });
  return bare ? number : number + SUFFIX[unit];
}

export function effort(pct: Reading) {
  if (pct == null) return "Sem leitura";
  if (pct < 5) return "Quase parado";
  if (pct < 60) return "Trabalhando leve";
  if (pct < 85) return "Trabalhando bastante";
  if (pct < 95) return "Quase no máximo";
  return "No máximo";
}

export type State = "ok" | "atencao" | "quente" | "semleitura" | "carregando";
export interface Summary {
  state: State;
  status: string;
  title: [string, string];
  hint: string;
}

const NO_GPU: Summary = {
  state: "semleitura",
  status: "Sem leitura",
  title: ["Não consegui ler", "a placa de vídeo."],
  hint: "O driver dela não respondeu. O resto segue normal.",
};
const NO_SENSORS: Summary = {
  state: "semleitura",
  status: "Sem leitura",
  title: ["Não consegui ler", "os sensores."],
  hint: "Estou tentando de novo sozinho.",
};
const LOADING: Summary = {
  state: "carregando",
  status: "Lendo os sensores",
  title: ["Só um instante,", "já vou te dizer."],
  hint: "A primeira leitura leva alguns segundos.",
};

export function summarize(data: Snapshot | null, points: Point[], failed: boolean): Summary {
  if (failed) return NO_SENSORS;
  const now = points.at(-1);
  if (!data || !now) return LOADING;
  if (now.gpuTemp == null) return NO_GPU;

  const recent = points.filter((point) => now.t - point.t <= AVERAGE_MS);
  const temperature = average(recent.map((point) => point.gpuTemp))!;
  if (Math.round(temperature) >= (mainGpu(data)?.temperature_max_c ?? FALLBACK_MAX_C)) {
    return {
      state: "quente",
      status: "Quente",
      title: ["Sua placa de vídeo", "esquentou demais."],
      hint: "Pause o jogo e veja se a saída de ar está livre.",
    };
  }

  const busiest = highest([
    average(recent.map((point) => point.cpuUse)),
    average(recent.map((point) => point.gpuUse)),
    average(recent.map((point) => point.memUse)),
  ]);
  const left = Math.max(0, Math.round(100 - (busiest ?? 0)));
  if (left < LOW_HEADROOM) {
    return {
      state: "atencao",
      status: "Atenção",
      title: ["Seu PC está no", "limite da força."],
      hint: data.fps
        ? `Sobram só ${left}%. Com o jogo aberto, isso é normal.`
        : `Sobram só ${left}%. Feche algum programa antes de jogar.`,
    };
  }
  return {
    state: "ok",
    status: "Tudo ok",
    title: ["Seu PC está", left < PLAY_HEADROOM ? "dando conta." : "fresco e folgado."],
    hint: `Sobram ${left}% de força.${left < PLAY_HEADROOM || data.fps ? "" : " Pode abrir o jogo."}`,
  };
}

export interface Line {
  /** Trechos contínuos. Onde faltou leitura, a linha quebra. */
  parts: [x: number, y: number][][];
  last: [x: number, y: number] | null;
}

/** Transforma as leituras em pontos do desenho; `now` fica em `width`. */
export function trace(
  points: Point[],
  pick: (point: Point) => Reading,
  span: number,
  width: number,
  toY: (value: number) => number,
): Line {
  const now = points.at(-1)?.t ?? 0;
  const step = Math.max(1000, (span / Math.max(width, 1)) * 3);
  const parts: Line["parts"] = [];
  let part: [number, number][] = [];
  let bucket: { key: number; t: number; total: number; count: number } | null = null;
  let previous: number | null = null;

  const flush = () => {
    if (!bucket) return;
    const t = bucket.t / bucket.count;
    part.push([width - ((now - t) / span) * width, toY(bucket.total / bucket.count)]);
    bucket = null;
  };
  const cut = () => {
    flush();
    if (part.length) parts.push(part);
    part = [];
  };

  for (const point of points) {
    if (now - point.t > span) continue;
    const value = pick(point);
    if (value == null || (previous != null && point.t - previous > 5000)) cut();
    previous = point.t;
    if (value == null) continue;
    const key = Math.floor(point.t / step);
    if (bucket && bucket.key !== key) flush();
    bucket ??= { key, t: 0, total: 0, count: 0 };
    bucket.t += point.t;
    bucket.total += value;
    bucket.count += 1;
  }
  cut();

  const current = points.length ? pick(points.at(-1)!) : null;
  const last: Line["last"] = current == null ? null : [width, toY(current)];
  if (last) parts.at(-1)?.push(last);
  return { parts, last };
}
