// Regras de Meus jogos e Programas abertos. Sem React, para dar para testar.
// Os tipos são o espelho de app/src-tauri/src/panel.rs. `null` significa "sem leitura".
import { byGame, playedTime, type Played } from "./played.ts";

export interface Exe {
  path: string;
  name: string;
}
export interface MyGame extends Exe {
  /** A mesma das partidas. */
  key: string;
  /** `false`: a pessoa disse que não é um jogo. */
  game: boolean;
  /** O arquivo ainda está no PC. */
  exists: boolean;
}
export interface OpenProgram {
  name: string;
  path: string | null;
  kind: "game" | "maybe_game" | "app";
  pid: number;
  windows: number;
  minimized: boolean;
  cpu_pct: number | null;
  memory_bytes: number | null;
  gpu_pct: number | null;
  refused: boolean;
}
export interface GameOptions {
  on: boolean;
  record: boolean;
  limit_s: number | null;
  warn_hot: boolean;
}
export interface GameOptionsInfo extends GameOptions {
  /** Tem anti-cheat. */
  protected: boolean;
}

export const LIMITS = [
  ["0", "Até eu parar"],
  ["60", "1 min"],
  ["180", "3 min"],
  ["300", "5 min"],
] as const;
export type Limit = (typeof LIMITS)[number][0];
/** Um tempo que não está na lista conta como "Até eu parar". */
export const limitOf = (seconds: number | null): Limit =>
  LIMITS.find(([id]) => id === String(seconds))?.[0] ?? "0";

export interface GameLine {
  key: string;
  name: string;
  /** `null`: não dá para ajustar. */
  path: string | null;
  last: Played | null;
  count: number;
}
/** Os jogados primeiro, do mais novo para o mais antigo. Depois os da lista, por nome. */
export function gameLines(rows: Played[], games: MyGame[]): GameLine[] {
  const known = new Map(games.map((game) => [game.key, game]));
  const played = byGame(rows)
    .filter(({ key }) => known.get(key)?.game !== false)
    .map(({ key, last, count }) => ({
      key,
      name: last.game.name,
      path: known.get(key)?.path ?? last.game.path,
      last,
      count,
    }));
  const seen = new Set(played.map(({ key }) => key));
  const waiting = games
    .filter(({ key, game, exists }) => game && exists && !seen.has(key))
    .sort((a, b) => a.name.localeCompare(b.name, "pt-BR"))
    .map(({ key, name, path }) => ({ key, name, path, last: null, count: 0 }));
  return [...played, ...waiting];
}

/** Linha embaixo do nome do programa. */
export function programNote({ kind, windows, minimized, refused }: OpenProgram): string {
  if (kind === "game") return "Jogo";
  if (kind === "maybe_game") return "Pode ser um jogo";
  const how = !windows
    ? "Escondido"
    : minimized
      ? "Minimizado"
      : windows === 1
        ? "1 janela"
        : `${windows} janelas`;
  return refused ? `${how}. Você disse que não é um jogo` : how;
}

/** O que a pessoa pode fazer com ele. Sem o arquivo, nada. */
export function programAction({ kind, path, refused }: OpenProgram): "adjust" | "is_game" | null {
  if (!path) return null;
  if (kind === "game") return "adjust";
  return kind === "maybe_game" || refused ? "is_game" : null;
}

/** Embaixo de "Gravar quando o jogo abrir". */
export const recordNote = (limit_s: number | null) =>
  limit_s ? `Para e salva depois de ${playedTime(limit_s)}` : "Salva quando o jogo fechar, ou em 2 horas";
