// Textos e contas da tela Otimizações. O Rust manda só os valores.
import { when } from "./bench.ts";
import type { IconName } from "./parts";

export type TweakId =
  | "modo-jogo"
  | "gravacao"
  | "mouse"
  | "janela"
  | "placa-energia"
  | "placa-clock";
export type TweakValue = "missing" | { number: number } | { mouse: [number, number, number] };

export interface TweakStatus {
  tweak: TweakId;
  now: TweakValue;
  on: boolean;
  /** Outro programa mudou depois do Coolhead. */
  changed: boolean;
}
export interface Entry {
  tweak: TweakId;
  before: TweakValue;
  after: TweakValue;
  at: number;
  state: "pending" | "on" | "undone" | "ended";
  until: number | null;
}
interface Range {
  min: number;
  max: number;
  step: number;
  suggested: number;
}
export interface TweaksInfo {
  items: TweakStatus[];
  entries: Entry[];
  restore_point: number | null;
  card: { name: string | null; power: Range | null; clock: Range | null } | null;
  recovered: boolean;
}
export type Outcome =
  | { kind: "done"; failed: TweakId[] }
  | { kind: "refused" | "protection_off" | "no_restore" | "no_point" | "card_refused" | "failed" }
  | { kind: "changed"; tweaks: TweakId[] };

interface Text {
  /** Na lista. */
  name: string;
  about: string;
  /** Na confirmação. */
  short: string;
  expect: string;
  warns?: true;
  feminine?: true;
}
export const TEXTS: Record<TweakId, Text> = {
  "modo-jogo": {
    name: "Ligar o Modo de Jogo do Windows",
    about: "O Windows dá prioridade ao jogo aberto",
    short: "Modo de Jogo do Windows",
    expect: "Pode não mudar nada se o PC já está livre",
  },
  gravacao: {
    name: "Desligar a gravação em segundo plano",
    about: "O Xbox Game Bar para de gravar sem você pedir",
    short: "Gravação em segundo plano",
    expect: "Não dá mais para salvar o que já passou",
    warns: true,
    feminine: true,
  },
  mouse: {
    name: "Desligar a aceleração do mouse",
    about: "O cursor anda igual com a mão rápida ou devagar",
    short: "Aceleração do mouse",
    expect: "A mira muda. Leva uns dias para acostumar",
    feminine: true,
  },
  janela: {
    name: "Otimizar jogos em janela",
    about: "Menos atraso em jogos DirectX 10 e 11",
    short: "Otimização de jogos em janela",
    expect: "Feche e abra o jogo depois",
    feminine: true,
  },
  "placa-energia": {
    name: "Limite de energia da placa",
    about: "Menos calor e consumo",
    short: "Limite de energia da placa",
    expect: "Pode perder FPS. Vale até reiniciar o PC",
    warns: true,
  },
  "placa-clock": {
    name: "Teto de clock da placa",
    about: "A placa não passa desta velocidade",
    short: "Teto de clock da placa",
    expect: "Pode perder FPS. Vale até reiniciar o PC",
    warns: true,
  },
};

export type Group = "jogos" | "placa";
export const GROUPS: { id: Group; name: string; icon: IconName; tweaks: TweakId[] }[] = [
  { id: "jogos", name: "Jogos", icon: "jogos", tweaks: ["modo-jogo", "gravacao", "mouse", "janela"] },
  { id: "placa", name: "Placa de vídeo", icon: "gpu", tweaks: ["placa-energia", "placa-clock"] },
];

/** O valor como a pessoa lê. */
export function valueText(tweak: TweakId, value: TweakValue): string {
  if (value === "missing") return tweak === "placa-clock" ? "Sem teto" : "Padrão do Windows";
  const on = "mouse" in value ? value.mouse[2] : value.number;
  if (tweak === "placa-energia") return `${Math.round(on / 1000)} W`;
  if (tweak === "placa-clock") return `${on.toLocaleString("pt-BR")} MHz`;
  return `${on ? "Ligad" : "Desligad"}${TEXTS[tweak].feminine ? "a" : "o"}`;
}

/** O valor que o ajuste põe. Os da placa vêm da escolha da pessoa. */
export function target(tweak: TweakId, chosen?: number): TweakValue {
  if (tweak === "mouse") return { mouse: [0, 0, 0] };
  if (tweak === "gravacao") return { number: 0 };
  return { number: chosen ?? 1 };
}

/** O que dá para escolher na placa: sempre abaixo do valor de agora. `null` se não sobra nada. */
export function cardRange(info: TweaksInfo, { tweak, now }: TweakStatus): Range | null {
  if (!tweak.startsWith("placa")) return null;
  const range = tweak === "placa-energia" ? info.card?.power : info.card?.clock;
  if (!range) return null;
  if (now === "missing" || "mouse" in now) return range;
  const steps = Math.ceil((now.number - range.min) / range.step) - 1;
  const max = Math.min(range.max, range.min + steps * range.step);
  return steps < 0 ? null : { ...range, max, suggested: Math.min(max, range.suggested) };
}

/** Já estava assim antes do Coolhead: não há o que ligar. */
export function already(info: TweaksInfo, status: TweakStatus): boolean {
  const { tweak, now, on } = status;
  if (on) return false;
  if (tweak === "placa-clock") return now !== "missing";
  if (tweak === "placa-energia") return !cardRange(info, status);
  return valueText(tweak, now) === valueText(tweak, target(tweak));
}

/** "1 ajuste", "2 ajustes" */
export const count = (total: number) => `${total} ${total === 1 ? "ajuste" : "ajustes"}`;

/** Com a hora também nos outros dias: "22 dez, 09:30". */
export function moment(at: number, today: Date): string {
  const day = when(at, today);
  if (day.includes(":")) return day;
  const time = new Date(at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  return `${day}, ${time}`;
}

export function endText({ tweak, state, until }: Entry, today: Date): string {
  if (state === "undone" && until != null) {
    const at = moment(until, today);
    return at.startsWith("hoje") ? `Desfeito ${at}` : `Desfeito em ${at}`;
  }
  return tweak.startsWith("placa") ? "Acabou ao reiniciar o PC" : "Voltou fora do Coolhead";
}

/** O que dizer depois de aplicar ou desfazer. `null` quando deu tudo certo. */
export function problemText(outcome: Outcome, undoing: boolean): string | null {
  if (outcome.kind === "changed" || outcome.kind === "protection_off") return null;
  if (outcome.kind === "done") {
    if (!outcome.failed.length) return null;
    const names = outcome.failed.map((id) => TEXTS[id].short).join(", ");
    return undoing ? `Não consegui desfazer: ${names}.` : `O Windows não aceitou: ${names}. Ficou como estava.`;
  }
  if (undoing) return "Você não deu a permissão. O ajuste continua ligado.";
  return {
    refused: "Você não deu a permissão. Nada mudou.",
    no_restore: "Este Windows não tem ponto de restauração. Sem ele, o Coolhead não aplica ajustes.",
    no_point: "O Windows não criou o ponto de restauração. Nada mudou.",
    card_refused: "A placa de vídeo não aceitou o ajuste. Nada mudou.",
    failed: "O programa de ajustes não terminou. Confira a lista antes de tentar de novo.",
  }[outcome.kind];
}
