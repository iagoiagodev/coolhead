// Regras da tela Histórico. Sem React, para dar para testar.
// O texto lido é o de app/src-tauri/src/history.rs: uma leitura por minuto. `null` significa "sem leitura".
import { HOUR, NEAR_LIMIT_C, type Point, type Reading, type Unit } from "./logic.ts";
import { hour, playedTime, type SessionsInfo } from "./played.ts";
import { curvePath, HEIGHT, WIDTH, type Curve, type Scale } from "./recording.ts";

export const MINUTE = 60_000;
const DAY = 24 * HOUR;

export type Metric = Exclude<keyof Point, "t">;
/** Na ordem do arquivo. */
export const METRICS: { id: Metric; name: string; unit: Unit }[] = [
  { id: "gpuTemp", name: "Temperatura da placa", unit: "temp" },
  { id: "cpuTemp", name: "Temperatura do processador", unit: "temp" },
  { id: "gpuUse", name: "Uso da placa", unit: "pct" },
  { id: "cpuUse", name: "Uso do processador", unit: "pct" },
  { id: "memUse", name: "Memória", unit: "pct" },
];
/** `step` é o tempo de cada ponto do gráfico, em minutos. */
export const PERIODS = {
  hora: { name: "1 hora", hours: 1, step: 1, last: "a última hora" },
  dia: { name: "24 horas", hours: 24, step: 2, last: "as últimas 24 horas" },
  semana: { name: "7 dias", hours: 168, step: 15, last: "os últimos 7 dias" },
  mes: { name: "30 dias", hours: 720, step: 60, last: "os últimos 30 dias" },
};
export type Period = keyof typeof PERIODS;

export type Values = [average: number, min: number, max: number] | null;
export type Minute = { t: number; cpuMax: Reading; gpuMax: Reading } & Record<Metric, Values>;

interface Parts {
  gpu: string | null;
  cpu_max: Reading;
  gpu_max: Reading;
}

/** Lê o arquivo. Linha cortada fica de fora, e de outra placa de vídeo só vale o resto do PC. */
export function parse(text: string, gpu: string | null, from: number): Minute[] {
  let parts: Parts = { gpu: null, cpu_max: null, gpu_max: null };
  const minutes: Minute[] = [];
  for (const line of text.split("\n")) {
    if (!line) continue;
    let read: Parts | [number, ...Values[]];
    try {
      read = JSON.parse(line);
    } catch {
      continue;
    }
    if (!Array.isArray(read)) {
      parts = read;
      continue;
    }
    const [t, gpuTemp, cpuTemp, gpuUse, cpuUse, memUse] = read;
    if (t < from) continue;
    const mine = parts.gpu === gpu;
    minutes.push({
      t,
      cpuMax: parts.cpu_max,
      gpuMax: mine ? parts.gpu_max : null,
      gpuTemp: mine ? gpuTemp : null,
      cpuTemp,
      gpuUse: mine ? gpuUse : null,
      cpuUse,
      memUse,
    });
  }
  // O relógio do PC pode ter voltado.
  return minutes.sort((a, b) => a.t - b.t);
}

export interface Summary {
  average: Reading;
  min: Reading;
  max: Reading;
}
export function summary(minutes: Minute[], metric: Metric): Summary {
  let [total, count, min, max] = [0, 0, Infinity, -Infinity];
  for (const { [metric]: values } of minutes) {
    if (!values) continue;
    total += values[0];
    count += 1;
    min = Math.min(min, values[1]);
    max = Math.max(max, values[2]);
  }
  return count ? { average: total / count, min, max } : { average: null, min: null, max: null };
}

/** Segundos desde `from` e a média de cada pedaço. Pedaço sem leitura fica vazio. */
export function curveOf(minutes: Minute[], metric: Metric, from: number, to: number, step: number): Curve {
  const size = step * MINUTE;
  const pieces = Array.from({ length: Math.ceil((to - from) / size) }, () => ({ total: 0, count: 0 }));
  for (const { t, [metric]: values } of minutes) {
    const piece = pieces[Math.floor((t - from) / size)];
    if (!values || !piece) continue;
    piece.total += values[0];
    piece.count += 1;
  }
  return pieces.map(({ total, count }, index) => [
    ((index + 0.5) * size) / 1000,
    count ? total / count : null,
  ]);
}

/** O fundo pintado embaixo da curva, um pedaço para cada trecho com leitura. */
export function areaPath(curve: Curve, duration: number, range: Scale): string {
  const x = (at: number) => ((at / duration) * WIDTH).toFixed(1);
  const parts: Curve[] = [[]];
  for (const point of curve) {
    if (point[1] == null) parts.push([]);
    else parts.at(-1)!.push(point);
  }
  return parts
    .filter((part) => part.length > 1)
    .map((part) => {
      const [first, last] = [part[0][0], part.at(-1)![0]];
      return `${curvePath(part, duration, range)}L${x(last)} ${HEIGHT}L${x(first)} ${HEIGHT}Z`;
    })
    .join("");
}

const two = (value: number) => String(value).padStart(2, "0");
export const dayOf = (ms: number) => {
  const date = new Date(ms);
  return `${two(date.getDate())}/${two(date.getMonth() + 1)}`;
};

/** As horas cheias, ou os dias, escritos embaixo do gráfico. */
export function marks(from: number, to: number, period: Period): { at: number; text: string }[] {
  const list: { at: number; text: string }[] = [];
  const date = new Date(from);
  date.setSeconds(0, 0);
  if (period === "hora") date.setMinutes(0);
  else date.setHours(0, 0);
  const next = {
    hora: () => date.setMinutes(date.getMinutes() + 15),
    dia: () => date.setHours(date.getHours() + 6),
    semana: () => date.setDate(date.getDate() + 1),
    mes: () => date.setDate(date.getDate() + 5),
  }[period];
  const text = period === "hora" || period === "dia" ? hour : dayOf;
  // Colado na ponta, o texto passaria do gráfico.
  const edge = (to - from) * 0.02;
  for (; date.getTime() <= to - edge; next()) {
    const at = date.getTime();
    if (at >= from + edge) list.push({ at: at - from, text: text(at) });
  }
  return list;
}

/** Leituras mais longe que isso não são seguidas, e uma queda menor que isso não acaba o aviso. */
const GAP = 5 * MINUTE;
/** Quanto abaixo do aviso a peça precisa ficar para contar que esfriou. */
const COOLED_C = 10;
const SHOWN = 6;

export interface Game {
  name: string;
  from: number;
  /** `null` com o jogo ainda aberto. */
  to: number | null;
}
export function gamesOf(info: SessionsInfo | null, now: number): Game[] {
  if (!info) return [];
  const { game } = info.now;
  const closed = info.rows
    .filter((row) => !row.recorded)
    .map((row): Game => ({ name: row.game.name, from: row.id, to: row.ended_ms }));
  return game ? [...closed, { name: game.name, from: now - game.seconds * 1000, to: null }] : closed;
}
/** O jogo que ficou mais tempo aberto entre as duas horas. */
function gameIn(games: Game[], from: number, to: number): Game | null {
  let [best, longest]: [Game | null, number] = [null, 0];
  for (const game of games) {
    const together = Math.min(game.to ?? Infinity, to) - Math.max(game.from, from);
    if (together > longest) [best, longest] = [game, together];
  }
  return best;
}

export interface Notice {
  at: number;
  part: "cpu" | "gpu";
  kind: "hot" | "cooled";
  celsius: number;
  text: string;
}
const TEMPERATURES = [
  { part: "gpu", metric: "gpuTemp", limit: "gpuMax" },
  { part: "cpu", metric: "cpuTemp", limit: "cpuMax" },
] as const;

/** Quando uma peça chegou perto do limite dela, e quando esfriou. As mais novas, da mais antiga para a última. */
export function notices(minutes: Minute[], games: Game[], now: number): Notice[] {
  const list: Notice[] = [];
  for (const { part, metric, limit } of TEMPERATURES) {
    let hot: { from: number; to: number; max: number; cooling: boolean } | null = null;
    let previous = 0;
    const finish = () => {
      if (!hot) return;
      const { from, to, max } = hot;
      const still = !hot.cooling && now - to < 2 * MINUTE;
      const time = playedTime((to - from) / 1000);
      const game = gameIn(games, from, to);
      const text = `${still ? "Já dura" : "Durou"} ${time}${game ? `, com ${game.name} aberto` : ""}`;
      list.push({ at: from, part, kind: "hot", celsius: max, text });
    };
    for (const minute of minutes) {
      const { t, [metric]: values, [limit]: top } = minute;
      if (!values || top == null) continue;
      if (hot && t - previous > GAP) {
        finish();
        hot = null;
      }
      previous = t;
      const [average, , max] = values;
      const warm = top - NEAR_LIMIT_C;
      if (average >= warm) {
        if (hot && t - hot.to > GAP) {
          finish();
          hot = null;
        }
        hot ??= { from: t, to: t, max, cooling: false };
        hot.to = t + MINUTE;
        hot.max = Math.max(hot.max, max);
        hot.cooling = false;
      } else if (hot) {
        hot.cooling = true;
        if (average > warm - COOLED_C) continue;
        finish();
        const game = gameIn(games, hot.from, hot.to);
        const closed = game?.to != null && game.to <= t + MINUTE;
        const text = closed
          ? `${game!.name} foi fechado às ${hour(game!.to!)}`
          : `Esfriou em ${playedTime(Math.max(MINUTE, t - hot.to) / 1000)}`;
        list.push({ at: t, part, kind: "cooled", celsius: average, text });
        hot = null;
      }
    }
    finish();
  }
  return list.sort((a, b) => a.at - b.at).slice(-SHOWN);
}
/** Sem temperatura e limite de nenhuma peça, não dá para dizer que nada esquentou. */
export const canWarn = (minutes: Minute[]) =>
  minutes.some((minute) => TEMPERATURES.some(({ metric, limit }) => minute[metric] && minute[limit] != null));

/** Ponto e vírgula e vírgula decimal: é assim que o Excel em português abre em colunas. */
export function csv(minutes: Minute[]): string {
  const unit = (kind: Unit) => (kind === "temp" ? "°C" : "%");
  const header = METRICS.flatMap(({ name, unit: kind }) => [
    `${name}, média (${unit(kind)})`,
    `${name}, maior (${unit(kind)})`,
  ]);
  const number = (value: number | undefined) => value?.toFixed(1).replace(".", ",") ?? "";
  const rows = minutes.map((minute) => {
    const values = METRICS.flatMap(({ id }) => [number(minute[id]?.[0]), number(minute[id]?.[2])]);
    const { t } = minute;
    return [`${dayOf(t)}/${new Date(t).getFullYear()} ${hour(t)}`, ...values].join(";");
  });
  // A marca do começo diz ao Excel que os acentos são UTF-8.
  return `\ufeff${[["Quando", ...header].join(";"), ...rows].join("\r\n")}\r\n`;
}

/** Desde quando há leituras, se for depois do começo do gráfico. */
export function since(minutes: Minute[], from: number, period: Period): string | null {
  const first = minutes[0]?.t;
  if (first == null || first - from <= Math.max(2, PERIODS[period].step) * MINUTE) return null;
  const today = Date.now() - first < DAY && new Date(first).getDate() === new Date().getDate();
  return `As leituras deste período começam ${today ? `hoje, ${hour(first)}` : `em ${dayOf(first)}, ${hour(first)}`}.`;
}
