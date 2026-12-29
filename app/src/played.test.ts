import assert from "node:assert/strict";
import { test } from "node:test";
import { demoSessions } from "./demo.ts";
import { byGame, clock, playedTime, summary, type Played } from "./played.ts";

const at = (hours: number, minutes: number) => new Date(2026, 11, 27, hours, minutes).getTime();
const played: Played = {
  id: at(20, 41),
  ended_ms: at(21, 53),
  game: { name: "Jogo", path: null },
  recorded: false,
  duration_s: 4320,
  average_fps: 131.6,
  low_1pct_fps: 101.2,
  cpu: { celsius: 78, at_ms: at(21, 12) },
  gpu: { celsius: 74, at_ms: at(21, 40) },
  worst: [],
  key: "jogo",
  record_over: null,
  note: "",
};

test("tempos curtos", () => {
  assert.deepEqual([45, 59.6, 200, 3600, 4320].map(playedTime), ["45 s", "1 min", "3 min", "1 h", "1 h 12 min"]);
  assert.deepEqual([134.9, 3734].map(clock), ["2:14", "1:02:14"]);
});

test("o resumo só fala do que foi lido", () => {
  assert.equal(summary(played, false), "Média 132 FPS. 1% mais lento 101. Placa chegou a 74 °C às 21:40.");
  const blind = { ...played, average_fps: null, low_1pct_fps: null };
  assert.equal(
    summary(blind, false),
    "Sem leitura de FPS. Placa chegou a 74 °C às 21:40 e processador a 78 °C às 21:12.",
  );
  assert.equal(summary({ ...blind, cpu: null, gpu: null }, false), "Sem leitura de FPS.");
  assert.equal(summary({ ...blind, gpu: null }, true), "Sem leitura de FPS. Processador chegou a 172 °F às 21:12.");
});

test("um jogo por linha, com a partida mais nova", () => {
  const games = byGame(demoSessions("resumo").rows);
  assert.equal(new Set(games.map((game) => game.key)).size, games.length);
  assert.ok(games[0].count > 1);
});
