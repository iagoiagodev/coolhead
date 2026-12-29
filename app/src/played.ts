// Regras da tela de jogos. Sem React, para dar para testar.
// Os tipos são o espelho de app/src-tauri/src/sessions.rs. `null` significa "sem leitura".
import { format, type Reading } from "./logic.ts";

export interface Peak {
  celsius: number;
  at_ms: number;
}
export interface Played {
  /** Quando começou, em ms. */
  id: number;
  ended_ms: number;
  game: { name: string; path: string | null };
  /** A pessoa mandou gravar. Sem isso, o Coolhead mediu sozinho. */
  recorded: boolean;
  duration_s: number;
  average_fps: Reading;
  low_1pct_fps: Reading;
  cpu: Peak | null;
  gpu: Peak | null;
  worst: number[];
  /** Igual para todas as partidas do mesmo jogo. */
  key: string;
  /** O melhor 1% mais lento de antes, que esta partida bateu. */
  record_over: Reading;
  /** O que a pessoa anotou na gravação. */
  note: string;
}
export interface Now {
  game: {
    name: string;
    path: string;
    /** Quanto dura cada gravação deste jogo. `null` é até a pessoa parar. */
    limit_s: number | null;
    seconds: number;
    fps: Reading;
  } | null;
  recording: {
    game: string;
    elapsed_s: number;
    limit_s: number | null;
    marks: number;
    fps: Reading;
  } | null;
  fps_state: "off" | "ready" | "needs_permission" | "failed";
  finished: number | null;
  problem: string | null;
  revision: number;
}
export interface SessionsInfo {
  now: Now;
  /** Da mais nova para a mais antiga. */
  rows: Played[];
}

/** "45 s", "3 min" ou "1 h 12 min" */
export function playedTime(seconds: number): string {
  if (seconds < 59.5) return `${Math.round(seconds)} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} h${rest ? ` ${rest} min` : ""}`;
}

const two = (value: number) => String(value).padStart(2, "0");
/** "2:14" ou "1:02:14" */
export function clock(seconds: number): string {
  const all = Math.floor(seconds);
  const minutes = Math.floor(all / 60) % 60;
  const hours = Math.floor(all / 3600);
  return `${hours ? `${hours}:${two(minutes)}` : minutes}:${two(all % 60)}`;
}
export function hour(ms: number): string {
  const date = new Date(ms);
  return `${two(date.getHours())}:${two(date.getMinutes())}`;
}

export const fps = (value: Reading) => (value == null ? "—" : String(Math.round(value)));

/** O resumo em uma linha: FPS primeiro, depois as temperaturas mais altas. */
export function summary(played: Played, fahrenheit: boolean): string {
  const { average_fps: average, low_1pct_fps: low, cpu, gpu } = played;
  const heat = (peak: Peak) => `${format(peak.celsius, "temp", fahrenheit)} às ${hour(peak.at_ms)}`;
  const parts = [average == null ? "Sem leitura de FPS." : `Média ${fps(average)} FPS.`];
  if (average != null && low != null) parts.push(`1% mais lento ${fps(low)}.`);
  if (gpu) {
    // Com FPS, a placa basta: a linha fica curta.
    const both = average == null && cpu ? ` e processador a ${heat(cpu)}` : "";
    parts.push(`Placa chegou a ${heat(gpu)}${both}.`);
  } else if (cpu) {
    parts.push(`Processador chegou a ${heat(cpu)}.`);
  }
  return parts.join(" ");
}

export interface GameRow {
  key: string;
  last: Played;
  count: number;
}
/** Um jogo por linha, o jogado por último primeiro. */
export function byGame(rows: Played[]): GameRow[] {
  const games = new Map<string, GameRow>();
  for (const played of rows) {
    const game = games.get(played.key);
    if (game) game.count += 1;
    else games.set(played.key, { key: played.key, last: played, count: 1 });
  }
  return [...games.values()];
}
