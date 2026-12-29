// Tipos e textos do Modo Jogo. O espelho de app/src-tauri/src/game_mode.rs.
import { hour } from "./played.ts";

export interface Named {
  path: string;
  name: string;
}
export interface Program extends Named {
  close: boolean;
  memory_bytes: number | null;
}
export type Step = "off" | "on" | "already" | "refused" | "missing" | "on-battery" | "failed";
export type Stop = "asked" | "closed" | "stayed" | "not-open";
export interface ActiveMode {
  game: Named;
  since_ms: number;
  priority: Step;
  power: Step;
  programs: (Named & { memory_bytes: number | null; state: Stop })[];
  ready: boolean;
}
export interface GameModeInfo {
  on: boolean;
  priority: boolean;
  power: boolean;
  /** Este Windows tem o plano de alto desempenho. */
  has_plan: boolean;
  programs: Program[];
  games: (Named & { on: boolean })[];
  active: ActiveMode | null;
  working: boolean;
  /** Ficou ligado da última vez, e já foi desfeito. */
  recovered: boolean;
  problem: string | null;
}

/** Quem mais usou o processador com o jogo na frente. O espelho de background.rs. */
export interface InGame {
  game: string;
  programs: (Named & { cpu_pct: number; memory_bytes: number | null; can_close: boolean })[];
}

/** Abaixo de 10%, com uma casa: "8,4% do processador". */
export const cpuText = (value: number) =>
  `${value.toLocaleString("pt-BR", { maximumFractionDigits: value < 10 ? 1 : 0 })}% do processador`;

export const PRIORITY: Record<Step, string> = {
  off: "Desligada",
  on: "Ligada agora",
  already: "O jogo já estava em prioridade alta",
  refused: "O jogo não deixou mudar",
  missing: "",
  "on-battery": "",
  failed: "O jogo não deixou mudar",
};
export const POWER: Record<Step, string> = {
  off: "Desligado",
  on: "Ligado agora. O PC esquenta e gasta mais",
  already: "Já era o plano deste PC",
  refused: "O Windows não deixou mudar",
  missing: "Este PC não tem esse plano",
  "on-battery": "Esperando a tomada",
  failed: "O Windows não deixou mudar",
};
export const STOPS: Record<Stop, string> = {
  asked: "Fechando",
  closed: "Fechado",
  stayed: "Continua aberto",
  "not-open": "Não estava aberto",
};

export function activeText({ programs, ready }: ActiveMode): string {
  if (!ready) return "Ligando...";
  const closed = programs.filter(({ state }) => state === "closed").length;
  const stayed = programs.filter(({ state }) => state === "stayed").map(({ name }) => name);
  const parts = [];
  if (closed) parts.push(`${closed} ${closed === 1 ? "programa fechado" : "programas fechados"}.`);
  if (stayed.length) parts.push(`${stayed.join(", ")} não fechou.`);
  return [...parts, "Tudo volta quando o jogo fechar."].join(" ");
}
export const activeTitle = ({ game, since_ms }: ActiveMode) => `Ligado em ${game.name} desde ${hour(since_ms)}`;

/** Sem jogo escolhido, a chave ligada não faz nada: a tela diz isso. */
export function waitingText({ on, games }: GameModeInfo): string {
  if (on && !games.some((game) => game.on)) return "Escolha embaixo em quais jogos ele liga.";
  return "Liga quando um jogo abre. Desfaz tudo quando ele fecha.";
}
