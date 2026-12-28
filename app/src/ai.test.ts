import assert from "node:assert/strict";
import { test } from "node:test";
import { appText, fromAi, guide, otherConfig, partList, turnedText, type AiApp } from "./ai.ts";

const today = new Date(2026, 11, 27, 21, 0);
const app = (part: Partial<AiApp>): AiApp => ({
  kind: "claude",
  name: "Claude (aplicativo)",
  two: false,
  state: "free",
  configured: false,
  seen: null,
  ...part,
});

test("só diz conectado com o que a IA fez e quando", () => {
  const seen = (day: number) => ({
    at: new Date(2026, 11, day, 20, 8).getTime(),
    what: "sensors" as const,
    name: "claude-ai",
  });
  const text = (day: number) => appText(app({ state: "connected", seen: seen(day) }), today);
  assert.equal(text(27), "Conectado. Leu as temperaturas às 20:08");
  assert.equal(text(12), "Conectado. Leu as temperaturas em 12 dez");
});

test("diz quando a IA leu os ajustes ou propôs um plano", () => {
  const at = new Date(2026, 11, 27, 20, 8).getTime();
  const text = (what: "tweaks" | "plan") =>
    appText(app({ state: "connected", seen: { at, what, name: "claude-ai" } }), today);
  assert.equal(text("tweaks"), "Conectado. Leu a lista de ajustes às 20:08");
  assert.equal(text("plan"), "Conectado. Propôs um plano de ajustes às 20:08");
});

test("diz o que falta em cada IA", () => {
  const text = (part: Partial<AiApp>) => appText(app(part), today);
  assert.equal(text({}), "Encontrado neste PC");
  assert.match(text({ two: true }), /^Encontrados/);
  assert.equal(text({ state: "waiting" }), "Falta terminar os passos");
  assert.match(text({ state: "waiting", configured: true }), /abrir de novo$/);
  assert.match(
    text({ kind: "claude_code", state: "waiting", configured: true }),
    /conversa nova/,
  );
  assert.match(text({ kind: "other", state: "waiting" }), /copia e cola$/);
});

test("diz se a conexão ligou ou desligou", () => {
  assert.equal(turnedText(true), "Conexão ligada");
  assert.equal(turnedText(false), "Conexão desligada");
});

test("escreve o pedido e as peças em português", () => {
  assert.equal(fromAi({ kind: "claude", name: "claude-ai" }), "do Claude");
  assert.equal(fromAi({ kind: "other", name: "cursor" }), "de outra IA (cursor)");
  assert.equal(partList(["gpu"]), "Placa de vídeo");
  assert.equal(partList(["cpu", "gpu", "disk"]), "Processador, placa de vídeo e disco");
});

test("o texto para copiar é válido", () => {
  const command = "C:\\Meu PC\\coolhead-mcp.exe";
  assert.deepEqual(JSON.parse(otherConfig(command)), { mcpServers: { coolhead: { command } } });
  assert.deepEqual(JSON.parse(`{${guide(app({}), command)!.value}}`), { coolhead: { command } });
  assert.match(guide(app({ kind: "claude_code" }), command)!.value, /-- "C:\\Meu PC\\.*"$/);
  assert.equal(guide(app({ kind: "codex", name: "ChatGPT" }), command)!.value, command);
  assert.equal(guide(app({ kind: "openbot" }), command), null);
});
