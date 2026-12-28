import assert from "node:assert/strict";
import test from "node:test";
import { activeText, waitingText, type ActiveMode, type GameModeInfo, type Stop } from "./gameMode.ts";

const active = (...states: Stop[]): ActiveMode => ({
  game: { path: "", name: "Jogo" },
  since_ms: 0,
  priority: "on",
  power: "on",
  programs: states.map((state, index) => ({ path: "", name: `P${index}`, memory_bytes: null, state })),
  ready: true,
});

test("conta os fechados e diz quem ficou", () => {
  assert.equal(activeText(active()), "Tudo volta quando o jogo fechar.");
  assert.equal(
    activeText(active("closed", "closed", "stayed", "not-open")),
    "2 programas fechados. P2 não fechou. Tudo volta quando o jogo fechar.",
  );
});

test("ligado sem jogo escolhido pede a escolha", () => {
  const info = { on: true, games: [{ path: "", name: "Jogo", on: false }] } as unknown as GameModeInfo;
  assert.match(waitingText(info), /Escolha/);
  assert.match(waitingText({ ...info, on: false }), /Liga quando/);
});
