// Regras do que a tela diz. Sem React, para dar para testar.
import type { BoardReading, BoardSample, DiskHealth, GpuVendor, Snapshot } from "./types";

export type Reading = number | null;

/** A RAM roda abaixo do que o pente anuncia. `null`: está certa, ou a leitura não deixa claro. */
export function slowMemory(modules: { configured_speed: Reading; rated_speed: Reading }[]) {
  const now = modules.map((module) => module.configured_speed || Infinity);
  // Todos andam na velocidade do pente mais lento.
  const rated = modules.map((module) => module.rated_speed || 0);
  const [slowest, limit] = [Math.min(...now), Math.min(...rated)];
  if (slowest === Infinity || limit === Infinity) return null;
  // 2666 e 2667 são a mesma. O dobro certo é placa-mãe que informa a metade.
  if (limit - slowest <= 50 || limit >= slowest * 2 - 10) return null;
  return { now: slowest, rated: limit };
}

export interface Point {
  t: number;
  cpuTemp: Reading;
  gpuTemp: Reading;
  gpuUse: Reading;
  cpuUse: Reading;
  memUse: Reading;
}

export type Unit = "temp" | "pct" | "watts" | "gb" | "mhz" | "rpm" | "volts" | "fps" | "ms" | "mbs";
export interface Row {
  id: string;
  label: string;
  unit: Unit;
  value: Reading;
  /** No lugar dos números, quando a leitura não é um. */
  text?: string;
  /** Por que não há leitura, quando o app sabe. */
  reason?: string;
}
export interface Group {
  title: string;
  rows: Row[];
}
export type Ranges = Record<string, { min: number; max: number }>;

export const HOUR = 3_600_000;
/** O estado usa a média dos últimos segundos, para não piscar entre um e outro. */
const AVERAGE_MS = 10_000;
export const NEAR_LIMIT_C = 10;
/** Até esta parte do limite, a peça está fria. */
const COLD_SHARE = 2 / 3;
const SERVICE_START_MS = 5000;

const CPU_REASON = {
  ready: undefined,
  not_installed: "falta o driver PawnIO",
  needs_service: "ligue a leitura",
  unsupported_cpu: "modelo sem leitura",
  failed: "driver sem resposta",
};
const BOARD_REASON: Record<BoardSample["state"], string> = {
  ready: "nenhum sensor respondeu",
  not_installed: "falta o driver PawnIO",
  needs_service: "ligue a leitura",
  portable: "o Coolhead não lê em notebook",
  unknown_chip: "chip não reconhecido",
  locked: "bloqueada pela placa-mãe",
  failed: "o chip não respondeu",
};
const FPS_REASON = {
  off: "desligado",
  ready: "nenhum jogo aberto",
  needs_permission: "ligue a leitura",
  failed: "o medidor parou",
};

const DISK_REASON: Record<DiskHealth["state"], string> = {
  ready: "o disco não informa",
  not_reported: "o disco não informa",
  needs_service: "ligue a leitura",
  asleep: "disco dormindo",
  failed: "o disco não respondeu",
};
const diskReason = (health: DiskHealth | null) =>
  health ? DISK_REASON[health.state] : "esperando o disco";
const sentence = (text: string) => text[0].toUpperCase() + text.slice(1);
const failure = (failing: boolean) =>
  failing ? "Pode falhar. Copie seus arquivos" : "Sem aviso de falha";

export const gb = (bytes: Reading) => (bytes == null ? null : bytes / 1024 ** 3);
export const mb = (bytes: Reading) => (bytes == null ? null : bytes / 1024 ** 2);

const known = (values: Reading[]) => values.filter((value) => value != null);
export const sum = (values: Reading[]) => {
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

type Gpu = Snapshot["gpus"][number];
/** A placa principal. O núcleo já põe na frente a escolhida, ou a dedicada com mais memória. */
export const mainGpu = (data: Snapshot): Gpu | undefined => data.gpus[0];

/** Nomes das placas, na ordem recebida. Duas iguais ganham um número. */
export function gpuNames(gpus: { name: string | null }[]) {
  const names = gpus.map(({ name }) => name || "Placa de vídeo");
  return names.map((name, index) => {
    const twins = names.filter((other) => other === name).length;
    return twins > 1 ? `${name} (${names.slice(0, index + 1).filter((n) => n === name).length})` : name;
  });
}

const gpuRows = (gpu: Gpu | undefined, id: string): Row[] => [
  { id: `${id}.temp`, label: "Temperatura", unit: "temp", value: gpu?.temperature_c ?? null },
  { id: `${id}.use`, label: "Uso", unit: "pct", value: gpu?.usage_pct ?? null },
  { id: `${id}.power`, label: "Consumo", unit: "watts", value: gpu?.power_w ?? null },
  { id: `${id}.vram`, label: "Memória", unit: "gb", value: gb(gpu?.vram_used_bytes ?? null) },
  { id: `${id}.clock`, label: "Velocidade", unit: "mhz", value: gpu?.core_clock_mhz ?? null },
  {
    id: `${id}.memclock`,
    label: "Velocidade da memória",
    unit: "mhz",
    value: gpu?.memory_clock_mhz ?? null,
  },
  { id: `${id}.fan`, label: "Ventoinha", unit: "pct", value: gpu?.fan_pct ?? null },
  { id: `${id}.rpm`, label: "Giro da ventoinha", unit: "rpm", value: gpu?.fan_rpm ?? null },
];

function boardRows({ state, temperatures, fans, voltages }: BoardSample): Row[] {
  // Notebook: não é uma leitura que falta, é uma que não existe.
  if (state === "portable") return [];
  const rows = (kind: string, unit: Unit, label: string, list: BoardReading[]) =>
    list.map(({ name, value }): Row => ({ id: `board.${kind}.${name}`, label: label + name, unit, value }));
  const all = [
    ...rows("fan", "rpm", "", fans),
    ...rows("temp", "temp", "Temperatura ", temperatures),
    ...rows("volts", "volts", "Tensão ", voltages),
  ];
  if (all.length) return all;
  return [{ id: "board", label: "Sensores", unit: "rpm", value: null, reason: BOARD_REASON[state] }];
}

/** O que Meu PC conta sobre os sensores da placa-mãe. */
export function boardFacts(data: Snapshot | null): [string, string][] {
  if (!data) return [];
  const { state, chip } = data.board;
  const facts: [string, string][] = [["Sensores", chip ?? sentence(BOARD_REASON[state])]];
  if (chip && state === "ready") facts.push(["Leitura", "Ainda não testada numa placa-mãe real"]);
  else if (chip) facts.push(["Leitura", sentence(BOARD_REASON[state])]);
  return facts;
}

/**
 * Tira o que este PC não tem: um sensor que nunca respondeu e não tem um motivo para mostrar.
 * O que já respondeu e parou continua, sem número.
 */
export const visible = (groups: Group[], ranges: Ranges): Group[] =>
  groups
    .map((group) => ({
      ...group,
      rows: group.rows.filter(
        (row) => row.value != null || row.text != null || row.reason != null || ranges[row.id],
      ),
    }))
    .filter((group) => group.rows.length);

export const busiestDisk = (data: Snapshot) =>
  data.disks.reduce<Snapshot["disks"][number] | undefined>(
    (busiest, disk) => ((disk.active_pct ?? -1) > (busiest?.active_pct ?? -1) ? disk : busiest),
    undefined,
  );

export function toPoint(data: Snapshot): Point {
  const gpu = mainGpu(data);
  const { used_bytes, total_bytes } = data.memory;
  return {
    t: data.timestamp_ms,
    cpuTemp: data.cpu.temperature_c,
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
  const names = gpuNames(data.gpus);
  const cpuReason = CPU_REASON[data.cpu.driver];
  const fpsReason = FPS_REASON[data.fps_state];
  return [
    ...data.gpus.map((gpu, index) => ({
      title: names.length > 1 ? names[index] : "Placa de vídeo",
      rows: gpuRows(gpu, index ? `gpu:${gpu.id}` : "gpu"),
    })),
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
    { title: "Placa-mãe", rows: boardRows(data.board) },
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
        ...data.disks.flatMap(({ name, active_pct, health }): Row[] => {
          const label = diskLabel(name);
          const reason = diskReason(health);
          const rows: Row[] = [
            { id: `disk.${name}`, label: `Uso ${label}`, unit: "pct", value: active_pct },
            {
              id: `disk.${name}.temp`,
              label: `Temperatura ${label}`,
              unit: "temp",
              value: health?.temperature_c ?? null,
              reason,
            },
            {
              id: `disk.${name}.used`,
              label: `Vida usada ${label}`,
              unit: "pct",
              value: health?.used_pct ?? null,
              reason,
            },
          ];
          if (health?.failing != null) {
            rows.push({
              id: `disk.${name}.failing`,
              label: `Saúde ${label}`,
              unit: "pct",
              value: null,
              text: failure(health.failing),
            });
          }
          return rows;
        }),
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

/** Quantas leituras vieram com valor. As que faltam não contam. */
export const answering = (groups: Group[]) =>
  groups.flatMap((group) => group.rows).filter((row) => row.value != null).length;

export interface Today {
  day: string;
  readings: number;
}
/** Soma as leituras do dia. Vira zero à meia-noite do PC. */
export function countToday(old: Today | null, readings: number, now: Date): Today {
  const day = now.toDateString();
  return { day, readings: (old?.day === day ? old.readings : 0) + readings };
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
  rpm: " RPM",
  volts: " V",
  fps: "",
  ms: " ms",
  mbs: " MB/s",
};
const DECIMALS: Partial<Record<Unit, number>> = { gb: 1, ms: 1, mbs: 1, volts: 2 };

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

export type State = "frio" | "ok" | "atencao" | "quente" | "semlimite" | "semleitura" | "carregando";
export type Part = "cpu" | "gpu";
export interface Status {
  state: State;
  word: string;
  /** O que aconteceu e o que fazer. Vazio quando basta a máxima. */
  note?: string;
  /** A pessoa resolve com o botão "Ligar leitura" ou "Atualizar leitura". */
  canTurnOn?: boolean;
}

const LOADING: Status = { state: "carregando", word: "Lendo o sensor" };
const missing = (note: string): Status => ({ state: "semleitura", word: "Sem leitura", note });

const CPU_MISSING: Record<Snapshot["cpu"]["driver"], Status> = {
  ready: missing("O processador não respondeu."),
  needs_service: { ...missing("O Windows só mostra a temperatura com a sua permissão."), canTurnOn: true },
  not_installed: { ...missing("Falta o driver que lê o processador."), canTurnOn: true },
  unsupported_cpu: missing("O Coolhead ainda não lê este modelo."),
  failed: missing("O driver PawnIO não respondeu."),
};
const VENDORS: Partial<Record<GpuVendor, string>> = { nvidia: "NVIDIA", amd: "AMD", intel: "Intel" };
function gpuMissing(gpu: Gpu | undefined) {
  if (!gpu) return "Nenhuma placa de vídeo encontrada.";
  const vendor = VENDORS[gpu.vendor];
  if (gpu.source === "windows" && vendor) return `O driver da ${vendor} não respondeu.`;
  return "Esta placa não informa a temperatura.";
}
/** Só placas NVIDIA já foram conferidas num PC de verdade. */
export const untested = (vendor: GpuVendor) =>
  vendor === "amd" || vendor === "intel" ? `Ainda não testada numa placa ${VENDORS[vendor]} real` : null;

const HOT: Record<Part, string> = {
  cpu: "Chegou ao limite do processador. Feche o programa mais pesado e confira a ventoinha.",
  gpu: "Chegou ao limite da placa. Pause o jogo e confira se a saída de ar está livre.",
};

export function partStatus(
  part: Part,
  data: Snapshot | null,
  points: Point[],
  failed: boolean,
): Status {
  if (failed) return missing("Os sensores pararam de responder. Tentando de novo.");
  const now = points.at(-1);
  if (!data || !now) return LOADING;
  const pick = (point: Point) => (part === "cpu" ? point.cpuTemp : point.gpuTemp);

  if (pick(now) == null) {
    if (part === "gpu") return missing(gpuMissing(mainGpu(data)));
    // O serviço leva alguns segundos para mandar a primeira leitura.
    if (data.cpu.driver === "needs_service" && now.t - points[0].t < SERVICE_START_MS) {
      return LOADING;
    }
    return CPU_MISSING[data.cpu.driver];
  }

  const limit = part === "cpu" ? data.cpu.temperature_max_c : mainGpu(data)?.temperature_max_c;
  if (limit == null) return { state: "semlimite", word: "Limite desconhecido" };
  const recent = points.filter((point) => now.t - point.t <= AVERAGE_MS);
  const temperature = Math.round(average(recent.map(pick))!);
  if (temperature >= limit) return { state: "quente", word: "Quente", note: HOT[part] };
  if (temperature >= limit - NEAR_LIMIT_C) return { state: "atencao", word: "Perto do limite" };
  if (temperature <= limit * COLD_SHARE) {
    return { state: "frio", word: part === "cpu" ? "Frio" : "Fria" };
  }
  return { state: "ok", word: "Normal" };
}

/** O FPS, a placa-mãe ou os discos esperam o serviço. O processador tem o próprio botão. */
export function needsService(data: Snapshot, points: Point[]) {
  if (data.timestamp_ms - (points[0]?.t ?? data.timestamp_ms) < SERVICE_START_MS) return false;
  return (
    data.fps_state === "needs_permission" ||
    data.board.state === "needs_service" ||
    data.disks.some((disk) => disk.health?.state === "needs_service")
  );
}

/** O que o disco conta sobre ele em Meu PC. */
export function diskFacts(
  data: Snapshot | null,
  number: Reading,
  fahrenheit: boolean,
): [string, string][] {
  const disk = data?.disks.find(({ name }) => number != null && name.split(" ")[0] === `${number}`);
  if (!disk) return [];
  const { health } = disk;
  if (health?.state !== "ready") {
    const reason = diskReason(health);
    return [["Saúde", sentence(reason)]];
  }
  const facts: [string, string | null][] = [
    ["Saúde", health.failing == null ? null : failure(health.failing)],
    ["Temperatura", health.temperature_c == null ? null : format(health.temperature_c, "temp", fahrenheit)],
    ["Vida usada", health.used_pct == null ? null : format(health.used_pct, "pct")],
    ["Tempo ligado", health.power_on_hours == null ? null : `${health.power_on_hours.toLocaleString("pt-BR")} h`],
    [
      "Total gravado",
      health.written_bytes == null
        ? null
        : `${(health.written_bytes / 1e12).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} TB`,
    ],
  ];
  return facts.map(([label, value]) => [label, value ?? "O disco não informa"]);
}

/** A maior leitura guardada, dizendo de quanto tempo ela é. */
export function peak(points: Point[], pick: (point: Point) => Reading) {
  const now = points.at(-1)?.t ?? 0;
  const value = highest(points.filter((point) => now - point.t <= HOUR).map(pick));
  if (value == null) return null;
  const wholeHour = points.at(-1)!.t - points[0].t >= HOUR - 60_000;
  return { value, period: wholeHour ? "na última hora" : "desde que abriu" };
}

export interface Line {
  /** Trechos contínuos. Onde faltou leitura, a linha quebra. */
  parts: [x: number, y: number][][];
  last: [x: number, y: number] | null;
  /** Onde a Cunha fica: na ponta esquerda da linha, ou em `from` quando ela passa dali. */
  mouth: [x: number, y: number] | null;
}

/**
 * Transforma as leituras em pontos do desenho: a mais nova fica em `width`, e a janela começa em `from`.
 * A linha pode passar um pouco de `from`: é o pedaço que a Cunha está comendo, e quem desenha corta ali.
 */
export function trace(
  points: Point[],
  pick: (point: Point) => Reading,
  span: number,
  width: number,
  toY: (value: number) => number,
  from = 0,
): Line {
  const room = Math.max(1, width - from);
  const now = points.at(-1)?.t ?? 0;
  // Junta as leituras a cada 3 px. As das duas pontas ficam como vieram: a média delas mudaria a
  // cada leitura e a linha tremeria.
  const step = (span / room) * 3;
  const oldest = points.findIndex((point) => now - point.t <= span + Math.max(5000, 3 * step));
  const first = Math.floor((points[oldest]?.t ?? 0) / step);
  const recent = Math.floor(now / step) - 1;
  const parts: Line["parts"] = [];
  let part: [number, number][] = [];
  let bucket: { key: number; t: number; total: number; count: number } | null = null;
  let previous: number | null = null;

  const flush = () => {
    if (!bucket) return;
    const t = bucket.t / bucket.count;
    part.push([width - ((now - t) / span) * room, toY(bucket.total / bucket.count)]);
    bucket = null;
  };
  const cut = () => {
    flush();
    if (part.length) parts.push(part);
    part = [];
  };

  for (const point of points.slice(Math.max(0, oldest))) {
    const value = pick(point);
    if (value == null || (previous != null && point.t - previous > 5000)) cut();
    previous = point.t;
    if (value == null) continue;
    const group = Math.floor(point.t / step);
    const key = step < 3000 || group === first || group >= recent ? point.t : group;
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
  while (parts.length && parts[0].at(-1)![0] < from) parts.shift();
  let mouth: Line["mouth"] = parts[0]?.[0] ?? null;
  if (mouth && mouth[0] < from) {
    const next = parts[0].findIndex(([x]) => x >= from);
    const [[x0, y0], [x1, y1]] = parts[0].slice(next - 1, next + 1);
    mouth = [from, y0 + ((from - x0) / (x1 - x0)) * (y1 - y0)];
  }
  return { parts, last, mouth };
}
