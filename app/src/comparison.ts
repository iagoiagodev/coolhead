// Testar FPS no jogo, com e sem a mudança: a regra e os textos. Sem React, para dar para testar.
// Os tipos são o espelho de app/src-tauri/src/comparison.rs. `null` significa "sem leitura".
import { count, TEXTS, type TweakId, type TweaksInfo } from "./tweaks.ts";

export type Subject = { kind: "game-mode" } | { kind: "tweaks"; tweaks: TweakId[] };
export interface Measure {
  average_fps: number;
  low_1pct_fps: number | null;
  low_01pct_fps: number | null;
  gpu_celsius: number | null;
}
export interface Test {
  id: number;
  subject: Subject;
  game: { name: string; path: string | null };
  with_first: boolean;
  without: Measure[];
  with: Measure[];
}
export interface ComparisonInfo {
  open: Test | null;
  /** O lado que falta gravar e o que vale agora. `null`: está mudando. */
  next: boolean | null;
  now: boolean | null;
  done: Test[];
  note: string | null;
}

export const PER_SIDE = 3;
export const MEASURES: [keyof Measure, string][] = [
  ["average_fps", "FPS médio"],
  ["low_1pct_fps", "1% mais lento"],
  ["low_01pct_fps", "0,1% mais lento"],
  ["gpu_celsius", "Temperatura da placa"],
];

export interface Compared {
  without: number[];
  with: number[];
  /** O teste do meio de cada lado, arredondado. */
  before: number;
  after: number;
  /** `null`: sem diferença. */
  gain: number | null;
  /** Quanto o jogo já varia de um teste para outro do mesmo lado. */
  spread: number;
}

const middle = (values: number[]) => Math.round([...values].sort((a, b) => a - b)[values.length >> 1]);
const range = (values: number[]) => Math.max(...values) - Math.min(...values);

/** Só há diferença quando todos os testes de um lado ficam acima ou abaixo de todos os do outro. */
export function compare(test: Test, key: keyof Measure): Compared | null {
  const read = (side: Measure[]) => side.map((measure) => measure[key]).filter((value) => value != null);
  const without = read(test.without);
  const after = read(test.with);
  if (without.length < PER_SIDE || after.length < PER_SIDE) return null;
  const apart = Math.min(...after) > Math.max(...without) || Math.max(...after) < Math.min(...without);
  const gain = middle(after) - middle(without);
  return {
    without,
    with: after,
    before: middle(without),
    after: middle(after),
    gain: apart && gain ? gain : null,
    spread: Math.round(Math.max(range(without), range(after))),
  };
}

export const signed = (gain: number) => `${gain > 0 ? "+" : "-"}${Math.abs(gain)}`;

/** O resumo embaixo do número grande. */
export function resultText(test: Test): string {
  const average = compare(test, "average_fps");
  if (!average) return "Sem leitura de FPS.";
  const { before, after, gain, spread } = average;
  if (gain == null) {
    const varies = spread ? ` O jogo já varia ${spread} FPS de um teste para outro.` : "";
    return `Foi ${before} sem e ${after} com.${varies}`;
  }
  const low = compare(test, "low_1pct_fps");
  const slow =
    low &&
    (low.gain == null
      ? " No 1% mais lento, sem diferença."
      : ` O 1% mais lento foi de ${low.before} para ${low.after}.`);
  return `${gain > 0 ? "Subiu" : "Caiu"} de ${before} para ${after}.${slow ?? ""}`;
}

/** "+9 FPS" ou "Sem diferença", para as listas. */
export function shortResult(test: Test): string {
  const average = compare(test, "average_fps");
  return average?.gain == null ? "Sem diferença" : `${signed(average.gain)} FPS`;
}

/** Onde cada ponto fica na linha, de 0 a 1. Diferença pequena não pode parecer grande. */
export function place({ without, with: after }: Compared, key: keyof Measure): (value: number) => number {
  const all = [...without, ...after];
  const least = key === "gpu_celsius" ? 20 : 40;
  const span = Math.max(least, range(all) * 1.2);
  const start = (Math.min(...all) + Math.max(...all) - span) / 2;
  return (value) => (value - start) / span;
}

export function subjectTitle(subject: Subject): string {
  if (subject.kind === "game-mode") return "Com e sem o Modo Jogo";
  const [first, ...others] = subject.tweaks;
  return others.length ? `Com e sem ${count(others.length + 1)}` : TEXTS[first].short;
}

/** Os nomes dos lados: sem e com. */
export function sideNames(subject: Subject): [string, string] {
  if (subject.kind === "game-mode") return ["Sem o Modo Jogo", "Com o Modo Jogo"];
  return subject.tweaks.length > 1
    ? ["Sem os ajustes", "Com os ajustes"]
    : ["Sem o ajuste", "Com o ajuste"];
}

/** O que só vale depois de reiniciar o PC não dá para comparar assim, e as políticas não são de jogo. */
export const canTest = (tweak: TweakId) =>
  !TEXTS[tweak].restart && !TEXTS[tweak].locks && !tweak.startsWith("placa");

/** Se todos estão ligados agora. */
export const allOn = (info: TweaksInfo, tweaks: TweakId[]) =>
  tweaks.every((id) => info.items.find((item) => item.tweak === id)?.on);

export const testNumber = (test: Test) =>
  Math.min(test.without.length + test.with.length + 1, PER_SIDE * 2);
