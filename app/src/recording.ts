// Regras da tela de uma gravação e do antes e depois. Sem React, para dar para testar.
// Os tipos são o espelho de app/src-tauri/src/recording.rs. `null` significa "sem leitura".
import { sensorText, type Range } from "./bench.ts";
import { degrees, format, type Reading } from "./logic.ts";
import { fps, type Played } from "./played.ts";

/** Segundo da gravação e valor. */
export type Curve = [at: number, value: Reading][];
export interface Opened {
  id: number;
  note: string;
  duration_s: number;
  end: "stopped" | "time_limit" | "game_closed";
  stats: {
    average_fps: number;
    low_1pct_fps: Reading;
    low_01pct_fps: Reading;
    cpu_usage_pct: Range | null;
    cpu_temperature_c: Range | null;
    cpu_clock_mhz: Range | null;
    gpu_usage_pct: Range | null;
    gpu_temperature_c: Range | null;
    gpu_clock_mhz: Range | null;
  };
  marks_s: number[];
  /** O quadro mais lento de cada pedaço. */
  frame_ms: Curve;
  fps: Curve;
  cpu_temperature_c: Curve;
  gpu_temperature_c: Curve;
  cpu_usage_pct: Curve;
  gpu_usage_pct: Curve;
}
export interface Change {
  difference: number;
  percent: number;
  verdict: "better" | "worse" | "same";
}
export interface BeforeAfter {
  before: Opened;
  after: Opened;
  change: {
    average_fps: Change;
    low_1pct_fps: Change | null;
    low_01pct_fps: Change | null;
    gpu_temperature_c: Reading;
    very_different_durations: boolean;
    pc_changed: boolean;
  };
}

export interface Scale {
  bottom: number;
  top: number;
  /** As linhas do fundo, de baixo para cima. */
  lines: number[];
}
/** Até quatro espaços, com números redondos nas pontas. */
export function scale(min: number, max: number): Scale {
  for (let size = 1; ; size *= 10) {
    for (const step of [size, 2 * size, 5 * size]) {
      const bottom = Math.floor(min / step) * step;
      const top = Math.max(Math.ceil(max / step) * step, bottom + step);
      const count = Math.round((top - bottom) / step);
      if (count <= 4) {
        return { bottom, top, lines: Array.from({ length: count + 1 }, (_, i) => bottom + i * step) };
      }
    }
  }
}

const known = (curves: Curve[]) =>
  curves.flatMap((curve) => curve.flatMap(([, value]) => (value == null ? [] : [value])));

/** Um engasgo enorme achataria o resto: a escala para em seis vezes o quadro médio. */
export function frameScale(opened: Opened): Scale {
  const usual = 1000 / Math.max(opened.stats.average_fps, 1);
  return scale(0, Math.min(Math.max(...known([opened.frame_ms]), usual), usual * 6));
}
/** O quadro que não coube no gráfico, em palavras. */
export function overTheTop(opened: Opened, { top }: Scale): string | null {
  const slowest = Math.max(...known([opened.frame_ms]), 0);
  return slowest > top ? `O quadro mais lento levou ${Math.round(slowest)} ms e passou do gráfico.` : null;
}
/** Escala em volta das leituras. `null` quando nenhuma chegou. */
export function aroundScale(curves: Curve[]): Scale | null {
  const values = known(curves);
  return values.length ? scale(Math.min(...values), Math.max(...values)) : null;
}
export function fromZero(curves: Curve[]): Scale | null {
  const values = known(curves);
  return values.length ? scale(0, Math.max(...values)) : null;
}
export const inDegrees = (curve: Curve, fahrenheit: boolean): Curve =>
  fahrenheit ? curve.map(([at, value]) => [at, value == null ? null : value * 1.8 + 32]) : curve;

/** Quadro de desenho: 1000 por 100, esticado na tela. */
export const WIDTH = 1000;
export const HEIGHT = 100;
export const heightOf = (value: number, { bottom, top }: Scale) =>
  HEIGHT * (1 - (Math.min(top, Math.max(bottom, value)) - bottom) / (top - bottom));

/** O caminho da curva. Onde não há leitura fica um buraco. */
export function curvePath(curve: Curve, duration: number, range: Scale): string {
  let open = false;
  let path = "";
  curve.forEach(([at, value], index) => {
    if (value == null) {
      open = false;
      return;
    }
    const x = Math.min(WIDTH, (at / Math.max(duration, 0.001)) * WIDTH).toFixed(1);
    path += `${open ? "L" : "M"}${x} ${heightOf(value, range).toFixed(1)}`;
    // Uma leitura sozinha entre dois buracos vira um ponto.
    if (!open && curve[index + 1]?.[1] == null) path += "h0";
    open = true;
  });
  return path;
}

const TICKS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400];
/** Os segundos escritos embaixo do gráfico, no máximo seis. */
export function ticks(duration: number): number[] {
  const step = TICKS.find((size) => duration / size <= 5.05) ?? Math.ceil(duration / 5);
  const list = [];
  for (let at = 0; at <= duration + step * 0.05; at += step) list.push(at);
  return list;
}

export type Figure = [label: string, average: string, max: string];
/** Uso, temperatura e velocidade de uma peça: a média e até onde foi. */
export function figures({ stats }: Opened, part: "cpu" | "gpu", fahrenheit: boolean): Figure[] {
  const row = (label: string, range: Range | null, text: (value: number) => string): Figure =>
    range ? [label, text(range.average), `até ${text(range.max)}`] : [label, "—", "Sem leitura"];
  return [
    row("Uso", stats[`${part}_usage_pct`], (value) => `${Math.round(value)}%`),
    row("Temperatura", stats[`${part}_temperature_c`], (value) => format(value, "temp", fahrenheit)),
    row("Velocidade", stats[`${part}_clock_mhz`], (value) => sensorText("clock", value, part)),
  ];
}

/** O resultado grande e a frase que explica. */
export function headlineOf({ before, after, change }: BeforeAfter): { big: string; text: string } {
  const [a, b] = [before.stats, after.stats];
  const from = Math.round(a.average_fps);
  const to = Math.round(b.average_fps);
  const low =
    a.low_1pct_fps == null || b.low_1pct_fps == null
      ? ""
      : ` O 1% mais lento foi de ${fps(a.low_1pct_fps)} para ${fps(b.low_1pct_fps)}.`;
  if (change.average_fps.verdict === "same" || from === to) {
    const same = from === to ? `Ficou em ${to} nas duas.` : `Foi de ${from} para ${to}. Isso varia sozinho.`;
    return { big: "Quase igual", text: same + low };
  }
  const up = to > from;
  return {
    big: `${up ? "+" : "−"}${Math.abs(to - from)}`,
    text: `${up ? "Subiu" : "Caiu"} de ${from} para ${to}.${low}`,
  };
}

export interface Row {
  label: string;
  /** Texto e tamanho da barra, de 0 a 1. Sem leitura não tem barra. */
  before: { text: string; size: number };
  after: { text: string; size: number };
  difference: string;
}
const percentText = (change: Change | null) => {
  if (!change) return "—";
  if (change.verdict === "same") return "Quase igual";
  return `${Math.abs(Math.round(change.percent))}% ${change.percent > 0 ? "a mais" : "a menos"}`;
};
export function rowsOf({ before, after, change }: BeforeAfter, fahrenheit: boolean): Row[] {
  const [a, b] = [before.stats, after.stats];
  // As três medidas de FPS dividem a mesma régua.
  const most = Math.max(a.average_fps, b.average_fps, 1);
  const row = (label: string, first: Reading, second: Reading, difference: Change | null): Row => {
    const side = (value: Reading) => ({ text: fps(value), size: Math.min(1, (value ?? 0) / most) });
    return { label, before: side(first), after: side(second), difference: percentText(difference) };
  };
  const heat = (value: Reading | undefined) => ({
    text: format(value, "temp", fahrenheit),
    size: Math.min(1, Math.max(0, (value ?? 0) / 100)),
  });
  const [cold, warm] = [a.gpu_temperature_c?.average, b.gpu_temperature_c?.average];
  let difference = "—";
  if (cold != null && warm != null) {
    const moved = degrees(warm, fahrenheit) - degrees(cold, fahrenheit);
    const unit = fahrenheit ? "°F" : "°C";
    difference = moved ? `${Math.abs(moved)} ${unit} ${moved > 0 ? "a mais" : "a menos"}` : "Igual";
  }
  return [
    row("FPS médio", a.average_fps, b.average_fps, change.average_fps),
    row("1% mais lento", a.low_1pct_fps, b.low_1pct_fps, change.low_1pct_fps),
    row("0,1% mais lento", a.low_01pct_fps, b.low_01pct_fps, change.low_01pct_fps),
    { label: "Temperatura da placa", before: heat(cold), after: heat(warm), difference },
  ];
}

/** O que pode estragar a comparação. */
export function warnings({ before, after, change }: BeforeAfter): string[] {
  const list = [];
  if (change.pc_changed) list.push("Peça, driver ou Windows mudou entre as duas gravações.");
  if (change.very_different_durations) list.push("Uma gravação durou mais que o dobro da outra.");
  if ([before, after].some((opened) => opened.end === "game_closed")) {
    list.push("O jogo fechou no meio de uma das gravações.");
  }
  return list;
}

export const recordings = (rows: Played[]) => rows.filter((played) => played.recorded);

export type Pair = [before: number, after: number];
/** A gravação e a anterior do mesmo jogo. Se ela é a primeira, a seguinte. */
export function pairFor(rows: Played[], id: number): Pair | null {
  const ids = recordings(rows)
    .map((played) => played.id)
    .sort((a, b) => a - b);
  const place = ids.indexOf(id);
  if (ids.length < 2 || place < 0) return null;
  return place ? [ids[place - 1], id] : [id, ids[1]];
}
/** Escolher a que já está do outro lado troca as duas. */
export function choose([before, after]: Pair, side: 0 | 1, id: number): Pair {
  if (id === (side ? before : after)) return [after, before];
  return side ? [before, id] : [id, after];
}
