// Regras da tela de testes. Sem React, para dar para testar.
// Os tipos são o espelho de crates/pcmon-bench. `null` significa "sem leitura".
import { degrees, type Reading } from "./logic.ts";

export type TestPart = "cpu" | "gpu" | "memory" | "disk";
export const PARTS: readonly TestPart[] = ["cpu", "gpu", "memory", "disk"];

export interface Range {
  average: number;
  max: number;
}
export type Score =
  | { part: "cpu"; all_points: number; one_points: number }
  | { part: "gpu"; points: number; average_fps: number; low_1pct_fps: Reading }
  | { part: "memory"; read_gb_s: number; latency_ns: number }
  | { part: "disk"; read_mb_s: number; write_mb_s: number };

export interface PcSetup {
  cpu: string | null;
  gpu: string | null;
  memory_bytes: number;
  memory_speed: Reading;
}
export type Outcome = Score & {
  id: number;
  version: number;
  /** Modelo da placa ou do disco testado. */
  device: string | null;
  /** A medida principal durante o teste. Na placa de vídeo, ms por quadro. */
  chart: number[];
  /** O quadro mais demorado de cada parte do teste, em ms. Vazio quando não foi guardado. */
  worst: number[];
  temperature_c: Range | null;
  clock_mhz: Range | null;
  power_w: Range | null;
  pc: PcSetup;
  note: string;
};

export type Phase =
  | "preparing"
  | "one_core"
  | "all_cores"
  | "scene"
  | "latency"
  | "speed"
  | "write"
  | "read";
export interface Sensor {
  now: Reading;
  range: Range | null;
}
export interface Run {
  queue: { part: TestPart; seconds: number; score: Score | null }[];
  current: number;
  elapsed_s: number;
  total_s: number;
  phase: Phase;
  value: Reading;
  chart: number[];
  /** Média e quadro mais lento desde o começo da cena, em ms. Só na placa de vídeo. */
  frame_ms: Range | null;
  temperature_c: Sensor;
  clock_mhz: Sensor;
  power_w: Sensor;
  fan_pct: Sensor;
}
export type RunEnd =
  | { kind: "finished" }
  | { kind: "stopped" }
  | { kind: "too_hot"; part: TestPart }
  | { kind: "failed"; part: TestPart; reason: string };
export interface BenchView {
  run: Run | null;
  end: RunEnd | null;
}

export const PART_NAMES: Record<TestPart, string> = {
  cpu: "Processador",
  gpu: "Placa de vídeo",
  memory: "Memória",
  disk: "Disco",
};
export const TESTING: Record<TestPart, string> = {
  cpu: "Testando o processador",
  gpu: "Testando a placa de vídeo",
  memory: "Testando a memória",
  disk: "Testando o disco",
};

const count = (value: number, digits = 0) =>
  value.toLocaleString("pt-BR", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
    useGrouping: "always",
  });

export interface Measure {
  label: string;
  unit: string;
  number: number;
  text: string;
}
const measure = (label: string, unit: string, number: number, digits = 0): Measure => ({
  label,
  unit,
  number,
  text: count(number, digits),
});

/** As duas medidas da lista. */
export function measures(score: Score): [Measure, Measure] {
  switch (score.part) {
    case "cpu":
      return [
        measure("Todos os núcleos", "pontos", score.all_points),
        measure("Um núcleo", "pontos", score.one_points),
      ];
    case "gpu":
      return [
        measure("Cena 3D", "pontos", score.points),
        measure("Média da cena", "FPS", score.average_fps),
      ];
    case "memory":
      return [
        measure("Velocidade", "GB/s", score.read_gb_s, 1),
        measure("Tempo de resposta", "ns", score.latency_ns),
      ];
    case "disk":
      return [
        measure("Leitura", "MB/s", score.read_mb_s),
        measure("Gravação", "MB/s", score.write_mb_s),
      ];
  }
}
export const EMPTY_LABELS: Record<TestPart, [string, string]> = {
  cpu: ["Todos os núcleos", "Um núcleo"],
  gpu: ["Cena 3D", "Média da cena"],
  memory: ["Velocidade", "Tempo de resposta"],
  disk: ["Leitura", "Gravação"],
};

/** O número grande da tela de cada peça, e o que é comparado. */
export const headline = (score: Score): Measure => measures(score)[score.part === "gpu" ? 1 : 0];

export const HEADLINES: Record<TestPart, { history: string; about: string; chart: string }> = {
  cpu: { history: "Pontos", about: "Todos os núcleos", chart: "Pontos durante o teste" },
  gpu: { history: "Média de FPS", about: "Cena 3D em 1920x1080", chart: "Tempo por quadro" },
  memory: { history: "Velocidade", about: "Leitura da memória", chart: "Velocidade durante o teste" },
  disk: { history: "Leitura", about: "Melhor volta da leitura em sequência", chart: "Leitura durante o teste" },
};
export const CHART_UNITS: Record<TestPart, string> = {
  cpu: "",
  gpu: " ms",
  memory: " GB/s",
  disk: " MB/s",
};

/** O número grande enquanto o teste roda. */
export function liveValue({ phase, value }: Pick<Run, "phase" | "value">) {
  const phases: Record<Phase, [about: string, unit: string, digits?: number]> = {
    preparing: ["Preparando", ""],
    one_core: ["Um núcleo", "pontos"],
    all_cores: ["Todos os núcleos", "pontos"],
    scene: ["Cena 3D em 1920x1080", "FPS"],
    latency: ["Tempo de resposta", "ns"],
    speed: ["Velocidade", "GB/s", 1],
    write: ["Gravação", "MB/s"],
    read: ["Leitura", "MB/s"],
  };
  const [about, unit, digits] = phases[phase];
  const number = phase === "scene" && value ? 1000 / value : value;
  return { about, unit, text: number == null ? "—" : count(number, digits) };
}

const milliseconds = (value: Reading | undefined) =>
  value == null || !Number.isFinite(value) ? "—" : `${count(value, 1)} ms`;

export interface FrameTimes {
  items: [label: string, value: string][];
  /** Por que falta algum número. */
  missing: string | null;
}
/** Tempo por quadro enquanto a placa de vídeo é testada. */
export function liveFrames({ phase, value, frame_ms }: Pick<Run, "phase" | "value" | "frame_ms">): FrameTimes {
  const waiting = phase === "scene" ? "Medindo os primeiros quadros" : "Preparando a cena 3D";
  return {
    items: [
      ["Tempo do quadro", milliseconds(phase === "scene" ? value : null)],
      ["Média", milliseconds(frame_ms?.average)],
      ["Mais lento", milliseconds(frame_ms?.max)],
    ],
    missing: frame_ms ? null : waiting,
  };
}
/** O mesmo, no resultado guardado. */
export function savedFrames(result: Outcome): FrameTimes | null {
  if (result.part !== "gpu") return null;
  const slowest = result.worst.length ? Math.max(...result.worst) : null;
  return {
    items: [
      ["Média", milliseconds(1000 / result.average_fps)],
      ["Mais lento", milliseconds(slowest)],
    ],
    missing: slowest == null ? "não foi guardado neste teste" : null,
  };
}

/** Resultados de uma peça, do mais novo para o mais antigo, só os que dá para comparar. */
export function history(results: Outcome[], part: TestPart): Outcome[] {
  const same = results.filter((result) => result.part === part);
  return same.filter((result) => result.version === same[0].version);
}

/** Abaixo disto, a mudança pode ser só o acaso de cada teste. O disco varia bem mais. */
const samePct = (part: TestPart) => (part === "disk" ? 15 : 3);
export type Change = "first" | "same" | "more" | "less";
export function change(now: Score, before: Score | undefined): { kind: Change; pct: number } {
  if (!before) return { kind: "first", pct: 0 };
  const old = headline(before).number;
  const pct = ((headline(now).number - old) / old) * 100;
  if (!Number.isFinite(pct) || Math.abs(pct) < samePct(now.part)) return { kind: "same", pct };
  return { kind: pct > 0 ? "more" : "less", pct };
}

export function changeText(now: Score, before: Score | undefined): string {
  const { kind, pct } = change(now, before);
  if (kind === "first") return "Primeiro teste";
  if (kind === "same") return "Sem diferença";
  return `${count(Math.abs(pct))}% ${kind === "more" ? "a mais" : "a menos"}`;
}

/** "4 FPS a mais que em 12 dez" */
export function changeSentence(now: Outcome, before: Outcome | undefined, today: Date): string {
  const { kind } = change(now, before);
  if (!before) return "Primeiro teste";
  const date = when(before.id, today);
  if (kind === "same") return `Sem diferença desde ${date}`;
  const [a, b] = [headline(now), headline(before)];
  const digits = a.unit === "GB/s" ? 1 : 0;
  const amount = count(Math.abs(a.number - b.number), digits);
  return `${amount} ${a.unit} a ${kind === "more" ? "mais" : "menos"} que ${/^\d/.test(date) ? "em " : ""}${date}`;
}

/** Só dá para dizer "o melhor desta placa" entre testes da mesma placa. */
const sameDevice = (a: Outcome, b: Outcome) => {
  if (a.part === "cpu") return a.pc.cpu === b.pc.cpu;
  if (a.part === "memory") return a.pc.memory_bytes === b.pc.memory_bytes;
  return a.device === b.device;
};

/** Passou o melhor resultado anterior da mesma peça por mais que o acaso de cada teste. */
export function isRecord(result: Outcome, results: Outcome[]): boolean {
  const before = results.filter((old) => old.id < result.id && sameDevice(old, result));
  return before.length > 0 && before.every((old) => change(result, old).kind === "more");
}

const THIS: Record<TestPart, string> = {
  cpu: "deste processador",
  gpu: "desta placa",
  memory: "desta memória",
  disk: "deste disco",
};
/** Teste redondo: 10, 50, 100 e depois de 100 em 100. */
const isRound = (count: number) => count === 10 || count === 50 || (count > 0 && count % 100 === 0);
/** "Teste nº 100 desta placa.", "O melhor dos 5 testes desta placa" ou "O melhor desta placa é 93 FPS" */
export function bestText(now: Outcome, results: Outcome[]): string {
  const same = results.filter((result) => sameDevice(result, now));
  if (same.length < 2) return HEADLINES[now.part].about;
  const count = same.filter((result) => result.id <= now.id).length;
  if (isRound(count)) return `Teste nº ${count} ${THIS[now.part]}.`;
  if (isRecord(now, results)) return `O melhor dos ${same.length} testes ${THIS[now.part]}`;
  const best = same.map(headline).reduce((a, b) => (b.number > a.number ? b : a));
  return `O melhor ${THIS[now.part]} é ${best.text} ${best.unit}`;
}

/** Traços do retrato, num quadro de 100 por 100: os normais e os engasgos. */
export interface Portrait {
  normal: string;
  slow: string;
  stroke: number;
}
/** Quanto acima do normal um quadro precisa demorar para virar engasgo. */
const SLOW = 1.35;
/**
 * O teste em volta da Cunha, no sentido do relógio. Cada traço é uma parte do teste e o tamanho é
 * o quadro mais demorado dela, comparado com o normal daquele teste.
 */
export function portrait(worst: number[], size: number): Portrait | null {
  if (!worst.length) return null;
  const usual = worst.toSorted((a, b) => a - b)[Math.floor(worst.length / 2)];
  const [wanted, stroke] = size < 60 ? [36, 2.6] : size < 200 ? [72, 1.35] : [144, 0.72];
  const count = Math.min(wanted, worst.length);
  const lines = { normal: "", slow: "" };
  for (let i = 0; i < count; i += 1) {
    const slice = worst.slice(
      Math.floor((i * worst.length) / count),
      Math.floor(((i + 1) * worst.length) / count),
    );
    const ratio = Math.max(...slice) / usual;
    const angle = ((34 + (292 * (i + 0.5)) / count) * Math.PI) / 180;
    const outer = Math.min(48.5, 29 + Math.max(0, (ratio - 1) * 18 + 4.4));
    const point = (radius: number) =>
      `${(50 + radius * Math.cos(angle)).toFixed(2)} ${(50 + radius * Math.sin(angle)).toFixed(2)}`;
    lines[ratio >= SLOW ? "slow" : "normal"] += `M${point(25)}L${point(outer)}`;
  }
  return { ...lines, stroke };
}

const MONTHS = "jan fev mar abr mai jun jul ago set out nov dez".split(" ");
/** "hoje, 19:32", "12 dez" ou "12 dez 2025" */
export function when(id: number, today: Date): string {
  const date = new Date(id);
  if (date.toDateString() === today.toDateString()) {
    const two = (value: number) => String(value).padStart(2, "0");
    return `hoje, ${two(date.getHours())}:${two(date.getMinutes())}`;
  }
  const day = `${date.getDate()} ${MONTHS[date.getMonth()]}`;
  return date.getFullYear() === today.getFullYear() ? day : `${day} ${date.getFullYear()}`;
}
export const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** Segundos de 5 em 5 abaixo de um minuto e meio; depois, minutos. */
export function duration(seconds: number): string {
  if (seconds < 50) return `${Math.max(5, Math.ceil(seconds / 5) * 5)} s`;
  return `${Math.max(1, Math.round(seconds / 60))} min`;
}
export function remaining(seconds: number): string {
  const text = duration(seconds);
  return `${text === "1 min" ? "falta" : "faltam"} ${text}`;
}
export function progress(elapsed: number, total: number): string {
  if (total < 90) return `${Math.floor(elapsed)} de ${Math.round(total)} s`;
  return `${Math.floor(elapsed / 60)} de ${Math.round(total / 60)} min`;
}

/** Nome curto da peça, sem a marca repetida nem o que não ajuda. */
export function deviceName(
  part: TestPart,
  pc: PcSetup | undefined,
  device: string | null | undefined,
): string {
  const clean = (name: string | null | undefined) =>
    (name ?? "")
      .replace(/\((R|TM)\)/gi, "")
      .replace(/^(\d+th Gen )?(AMD|Intel|NVIDIA) /i, "")
      .replace(/ (\d+-Core )?(Processor|CPU)( @.*)?$/i, "")
      .replace(/\s+/g, " ")
      .trim();
  if (part === "cpu") return clean(pc?.cpu);
  if (part === "gpu") return clean(device ?? pc?.gpu);
  if (part === "disk") return device ?? "";
  if (!pc?.memory_bytes) return "";
  const size = `${Math.round(pc.memory_bytes / 1024 ** 3)} GB`;
  return pc.memory_speed ? `${size}, ${pc.memory_speed} MT/s` : size;
}

export function sensorText(
  kind: "temperature" | "clock" | "power" | "fan",
  value: Reading | undefined,
  part: TestPart,
  fahrenheit = false,
): string {
  if (value == null) return "—";
  if (kind === "temperature") return `${degrees(value, fahrenheit)} °${fahrenheit ? "F" : "C"}`;
  if (kind === "power") return `${count(value)} W`;
  if (kind === "fan") return `${count(value)}%`;
  return part === "cpu" ? `${count(value / 1000, 2)} GHz` : `${count(value)} MHz`;
}

/** Duas linhas: a temperatura mais alta e o resto, ou o motivo de não haver leitura. */
export function duringTest(result: Outcome, fahrenheit: boolean): [string, string] {
  const { part, temperature_c, clock_mhz, power_w } = result;
  if (part === "memory") return ["—", "Sem sensor de temperatura"];
  if (part === "disk") return ["—", "Temperatura sem leitura"];
  const rest = [
    clock_mhz && sensorText("clock", clock_mhz.average, part),
    power_w && sensorText("power", power_w.average, part),
  ].filter(Boolean);
  if (!temperature_c) return ["—", [...rest, "sem temperatura"].join(", ").replace(/^s/, "S")];
  return [
    `Até ${sensorText("temperature", temperature_c.max, part, fahrenheit)}`,
    rest.join(", "),
  ];
}

export type Detail = [label: string, value: string, note: string];
/** As leituras embaixo do gráfico do resultado. */
export function details(now: Outcome, before: Outcome | undefined, fahrenheit: boolean): Detail[] {
  const row = (label: string, pick: (result: Outcome) => string, missing = "Sem leitura"): Detail => {
    const value = pick(now);
    const old = before && pick(before);
    return [label, value, value === "—" ? missing : old && old !== "—" ? `Antes ${old}` : ""];
  };
  const other = (result: Outcome) => {
    const list = measures(result);
    const { text, unit } = list[result.part === "gpu" ? 0 : 1];
    return unit === "pontos" ? text : `${text} ${unit}`;
  };
  const rows: Detail[] = [
    row(now.part === "gpu" ? "Pontos" : measures(now)[1].label, other),
  ];
  if (now.part === "gpu") {
    rows.push(
      row("1% mais lento", (r) =>
        r.part === "gpu" && r.low_1pct_fps != null ? `${count(r.low_1pct_fps)} FPS` : "—",
      ),
    );
  }
  rows.push(
    row(
      "Temp. máxima",
      (r) => sensorText("temperature", r.temperature_c?.max, r.part, fahrenheit),
      now.part === "memory" ? "Sem sensor" : undefined,
    ),
  );
  if (now.part === "cpu" || now.part === "gpu") {
    rows.push(
      row("Clock médio", (r) => sensorText("clock", r.clock_mhz?.average, r.part)),
      row("Consumo médio", (r) => sensorText("power", r.power_w?.average, r.part)),
    );
  }
  return rows;
}

/** Topo da escala: o primeiro número redondo acima de tudo. */
export function chartTop(values: number[]): number {
  const max = Math.max(...values, 0);
  if (!max) return 1;
  const size = 10 ** Math.floor(Math.log10(max));
  return [1, 2, 4, 6, 8, 10].map((step) => step * size).find((top) => top >= max * 1.02) ?? 20 * size;
}
export const axis = (value: number, part: TestPart) =>
  value === 0 ? "0" : count(value, value % 1 ? 1 : 0) + CHART_UNITS[part];

/** Caminho do desenho, até `width`. `slots` é quantos pontos cabem. */
export function chartPath(
  values: number[],
  slots: number,
  top: number,
  width: number,
  height: number,
): string {
  const x = (index: number) => (Math.min(1, index / Math.max(slots - 1, 1)) * width).toFixed(1);
  const y = (value: number) => (height - (value / top) * height).toFixed(1);
  return values.map((value, i) => `${i ? "L" : "M"}${x(i)} ${y(value)}`).join("");
}

export function endText(end: RunEnd | null): string | null {
  if (end?.kind === "stopped") return "Teste parado. Nada foi salvo.";
  if (end?.kind === "too_hot") {
    const part = end.part === "cpu" ? "O processador" : "A placa de vídeo";
    return `${part} chegou no limite de temperatura e o teste parou. Nada foi salvo. Confira as ventoinhas e a saída de ar.`;
  }
  if (end?.kind === "failed") {
    return `O teste não terminou (${PART_NAMES[end.part].toLowerCase()}): ${end.reason}. Nada foi salvo.`;
  }
  return null;
}
