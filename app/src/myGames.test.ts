import assert from "node:assert/strict";
import { test } from "node:test";
import { demoMyGames, demoOpenPrograms, demoSessions } from "./demo.ts";
import { gameLines, limitOf, programAction, programNote, recordNote } from "./myGames.ts";

test("junta as partidas com a lista da pessoa", () => {
  const { rows } = demoSessions("nenhum");
  const lines = gameLines(rows, demoMyGames);
  assert.equal(lines[0].name, "Jogo de exemplo");
  assert.ok(lines[0].path, "o caminho vem da lista");
  const waiting = lines.at(-1)!;
  assert.deepEqual([waiting.name, waiting.last, waiting.count], ["Jogo novo de exemplo", null, 0]);
  assert.ok(!lines.some(({ name }) => name === "Jogo apagado de exemplo"));
  assert.deepEqual(gameLines([], []), []);
});

test("o que não é jogo sai da lista, com as partidas", () => {
  const { rows } = demoSessions("nenhum");
  const refused = demoMyGames.map((game) => ({ ...game, game: false }));
  assert.ok(!gameLines(rows, refused).some(({ name }) => name === "Jogo de exemplo"));
});

test("um jogo apagado do PC continua se tiver partidas", () => {
  const { rows } = demoSessions("nenhum");
  const gone = demoMyGames.map((game) => ({ ...game, exists: false }));
  const lines = gameLines(rows, gone);
  assert.ok(lines.some(({ name }) => name === "Jogo de exemplo"));
  assert.ok(lines.every(({ last }) => last));
});

test("cada programa tem a sua ação", () => {
  const [game, maybe, app] = demoOpenPrograms(false);
  assert.deepEqual([programNote(game), programAction(game)], ["Jogo", "adjust"]);
  assert.deepEqual([programNote(maybe), programAction(maybe)], ["Pode ser um jogo", "is_game"]);
  assert.deepEqual([programNote(app), programAction(app)], ["14 janelas", null]);
  assert.equal(programNote({ ...app, windows: 1 }), "1 janela");
  assert.equal(programNote({ ...app, windows: 0 }), "Escondido");
  const refused = { ...app, windows: 1, refused: true };
  assert.match(programNote(refused), /não é um jogo/);
  assert.equal(programAction(refused), "is_game");
  assert.equal(programAction({ ...refused, path: null }), null);
});

test("o tempo de gravação", () => {
  assert.equal(limitOf(180), "180");
  assert.equal(limitOf(null), "0");
  assert.equal(limitOf(45), "0");
  assert.match(recordNote(180), /3 min/);
  assert.match(recordNote(null), /fechar/);
});
