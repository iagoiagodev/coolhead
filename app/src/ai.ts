import { capital, when, type TestPart } from "./bench.ts";
import type { TweakId } from "./tweaks.ts";

export type AiKind = "claude" | "claude_code" | "codex" | "openbot" | "other";
export interface AiSeen {
  at: number;
  what: "sensors" | "parts" | "programs" | "results" | "sessions" | "test" | "tweaks" | "plan";
  name: string;
}
export interface AiApp {
  kind: AiKind;
  name: string;
  /** Uma linha para dois programas que usam a mesma configuração. */
  two: boolean;
  state: "free" | "waiting" | "connected";
  /** A conexão está na configuração da IA. */
  configured: boolean;
  seen: AiSeen | null;
}
interface Asked {
  id: number;
  kind: AiKind;
  name: string;
}
export interface AiTest extends Asked {
  ask: "test";
  parts: TestPart[];
  seconds: number;
  reason: string;
}
export interface AiPlan extends Asked {
  ask: "plan";
  items: { tweak: TweakId; reason: string }[];
  /** Falta ligar a Proteção do Sistema para criar o ponto de restauração. */
  protection_off: boolean;
}
export type AiRequest = AiTest | AiPlan;
export interface AiInfo {
  on: boolean;
  problem: string | null;
  /** Caminho do coolhead-mcp.exe, para conectar à mão. */
  command: string;
  apps: AiApp[];
  request: AiRequest | null;
}

const DID: Record<AiSeen["what"], string> = {
  sensors: "Leu as temperaturas",
  parts: "Leu as peças do PC",
  programs: "Leu os programas abertos",
  results: "Leu os resultados dos testes",
  sessions: "Leu as partidas dos jogos",
  test: "Pediu um teste",
  tweaks: "Leu a lista de ajustes",
  plan: "Propôs um plano de ajustes",
};
export const clock = (ms: number) => when(ms, new Date(ms)).replace("hoje, ", "");

/** "Conectado. Leu as temperaturas às 20:38" */
export function seenText({ at, what }: AiSeen, today: Date): string {
  const text = when(at, today);
  return `Conectado. ${DID[what]} ${text.startsWith("hoje") ? `às ${clock(at)}` : `em ${text}`}`;
}

/** O que o leitor de tela diz quando a conexão muda. */
export const turnedText = (on: boolean) => (on ? "Conexão ligada" : "Conexão desligada");

/** A segunda linha de cada IA na lista. */
export function appText(app: AiApp, today: Date): string {
  if (app.state === "connected") return app.seen ? seenText(app.seen, today) : "Conectado";
  if (app.kind === "other") return "Qualquer programa que aceite MCP. Você copia e cola";
  if (app.state === "free")
    return app.two
      ? "Encontrados neste PC. Uma conexão vale para os dois"
      : "Encontrado neste PC";
  if (!app.configured) return "Falta terminar os passos";
  return app.kind === "claude_code"
    ? "Falta abrir uma conversa nova nele"
    : "Falta fechar por completo e abrir de novo";
}

/** "Pedido do Claude": o nome de outra IA é o que ela mesma informou. */
export function fromAi({ kind, name }: Pick<AiRequest, "kind" | "name">): string {
  if (kind === "other") return name ? `de outra IA (${name})` : "de outra IA";
  return { claude: "do Claude", claude_code: "do Claude Code", codex: "do ChatGPT ou Codex", openbot: "do OpenBot" }[
    kind
  ];
}

const IN_TEXT: Record<TestPart, string> = {
  cpu: "processador",
  gpu: "placa de vídeo",
  memory: "memória",
  disk: "disco",
};
export function partList(parts: readonly TestPart[]): string {
  const names = parts.map((part) => IN_TEXT[part]);
  const last = names.pop() ?? "";
  return capital(names.length ? `${names.join(", ")} e ${last}` : last);
}

export interface Guide {
  title: string;
  who: string;
  added: [string, string];
  reopen: [string, string];
  manual: string;
  label: string;
  value: string;
}
/** Os passos das IAs em que o próprio Coolhead põe a conexão. */
export function guide(app: AiApp, command: string): Guide | null {
  if (app.kind === "claude")
    return {
      title: "Conectar o Claude",
      who: "o Claude",
      added: ["O Coolhead já adicionou a conexão no Claude", "Guardou uma cópia da configuração antes"],
      reopen: ["Feche o Claude por completo e abra de novo", "Feche também pelo ícone perto do relógio"],
      manual:
        "Não apareceu? No Claude, abra Settings, Developer, Edit Config e cole dentro de mcpServers",
      label: "Configuração",
      value: `"coolhead": { "command": ${JSON.stringify(command)} }`,
    };
  if (app.kind === "claude_code")
    return {
      title: "Conectar o Claude Code",
      who: "o Claude Code",
      added: ["O Coolhead já adicionou a conexão no Claude Code", "Vale para todos os seus projetos"],
      reopen: [
        "Abra uma conversa nova no Claude Code",
        "Digite /mcp para ver se o Coolhead está na lista",
      ],
      manual: "Não apareceu? Rode este comando no terminal",
      label: "Comando",
      value: `claude mcp add --scope user coolhead -- ${command.includes(" ") ? `"${command}"` : command}`,
    };
  if (app.kind === "codex") {
    const chat = app.name !== "Codex";
    const who = app.two ? "o ChatGPT ou o Codex" : `o ${app.name}`;
    return {
      title: `Conectar ${app.two ? "o ChatGPT e o Codex" : who}`,
      who,
      added: [
        "O Coolhead já adicionou a conexão",
        chat
          ? "Vale para o aplicativo do ChatGPT e para o Codex. No navegador, não funciona"
          : "Guardou uma cópia da configuração antes",
      ],
      reopen: chat
        ? ["Feche o ChatGPT por completo e abra de novo", app.two ? "No Codex, abra uma conversa nova" : ""]
        : ["Abra uma conversa nova no Codex", ""],
      manual: chat
        ? "Não apareceu? No ChatGPT, abra Settings, MCP servers, Add server e escolha STDIO"
        : "Não apareceu? Rode este comando no terminal",
      label: "Comando",
      value: chat
        ? command
        : `codex mcp add coolhead -- ${command.includes(" ") ? `"${command}"` : command}`,
    };
  }
  return null;
}

export const otherConfig = (command: string) =>
  JSON.stringify({ mcpServers: { coolhead: { command } } }, null, 2);
