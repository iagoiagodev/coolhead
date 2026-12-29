import assert from "node:assert/strict";
import { test } from "node:test";
import { demoHistory } from "./demo.ts";
import {
  areaPath,
  canWarn,
  csv,
  curveOf,
  gamesOf,
  marks,
  MINUTE,
  notices,
  parse,
  PERIODS,
  since,
  summary,
  type Minute,
} from "./history.ts";
import { HOUR } from "./logic.ts";
import { scale } from "./recording.ts";

const start = new Date(2026, 11, 29, 20, 0).getTime();
const at = (minute: number) => start + minute * MINUTE;
const minute = (index: number, gpu: number | null): Minute => ({
  t: at(index),
  cpuMax: 95,
  gpuMax: 84,
  gpuTemp: gpu == null ? null : [gpu, gpu - 1, gpu + 1],
  cpuTemp: [60, 55, 70],
  gpuUse: null,
  cpuUse: [10, 5, 40],
  memUse: [50, 50, 50],
});
const run = (...pieces: [count: number, gpu: number | null][]) =>
  pieces.flatMap(([count, gpu]) => Array<number | null>(count).fill(gpu)).map((gpu, index) => minute(index, gpu));
const texts = (minutes: Minute[], games = [] as ReturnType<typeof gamesOf>, now = at(600)) =>
  notices(minutes, games, now).map(({ kind, celsius, text }) => [kind, celsius, text]);

test("lê o arquivo e pula o que não vale", () => {
  const lines = [
    "",
    `{"gpu":"velha","cpu_max":95,"gpu_max":88}`,
    `[${at(1)},[50.0,49,51],[60,59,61],null,null,null]`,
    `{"gpu":"nova","cpu_max":95,"gpu_max":84}`,
    `[${at(3)},[70,69,71],null,null,null,[40,40,40]]`,
    `[${at(2)},[71,70,72],null,null,null,null]`,
    `[${at(-9)},[71,70,72],null,null,null,null]`,
    `[${at(4)},[7`,
  ];
  const minutes = parse(lines.join("\n"), "nova", start);
  assert.deepEqual(minutes.map(({ t }) => t), [at(1), at(2), at(3)]);
  assert.deepEqual([minutes[0].gpuTemp, minutes[0].gpuMax, minutes[0].cpuTemp], [null, null, [60, 59, 61]]);
  assert.deepEqual([minutes[2].gpuTemp, minutes[2].gpuMax], [[70, 69, 71], 84]);
});

test("média, menor e maior vêm dos minutos", () => {
  const minutes = run([1, 50], [1, null], [1, 60]);
  assert.deepEqual(summary(minutes, "gpuTemp"), { average: 55, min: 49, max: 61 });
  assert.deepEqual(summary(minutes, "gpuUse"), { average: null, min: null, max: null });
});

test("a curva deixa buraco onde não houve leitura", () => {
  const minutes = run([2, 50], [2, null], [1, 60], [1, 70]);
  const curve = curveOf(minutes, "gpuTemp", start, at(6), 2);
  assert.deepEqual(curve, [[60, 50], [180, null], [300, 65]]);
  const area = areaPath([[0, 0], [1, 10], [2, null], [3, 10], [4, 0]], 4, scale(0, 10));
  assert.equal(area.split("Z").length, 3);
});

test("as marcas ficam em horas cheias", () => {
  const day = marks(start, start + 24 * HOUR, "dia");
  assert.deepEqual(day.map(({ text }) => text), ["00:00", "06:00", "12:00", "18:00"]);
  const near = marks(at(7), at(67), "hora");
  assert.deepEqual(near.map(({ text }) => text), ["20:15", "20:30", "20:45", "21:00"]);
  assert.equal(marks(start, start + 168 * HOUR, "semana").length, 7);
});

test("avisa o que esquentou e quando esfriou", () => {
  const minutes = run([5, 50], [12, 76], [3, 70], [5, 52]);
  assert.deepEqual(texts(minutes), [
    ["hot", 77, "Durou 12 min"],
    ["cooled", 52, "Esfriou em 3 min"],
  ]);
  const game = { name: "Jogo", from: at(0), to: at(18) };
  assert.deepEqual(texts(minutes, [game]), [
    ["hot", 77, "Durou 12 min, com Jogo aberto"],
    ["cooled", 52, "Jogo foi fechado às 20:18"],
  ]);
});

test("uma queda curta não acaba o aviso, e um buraco não vira esfriou", () => {
  assert.deepEqual(texts(run([5, 76], [3, 70], [5, 78], [30, null], [5, 50])), [["hot", 79, "Durou 13 min"]]);
  assert.deepEqual(texts(run([5, 76]), [], at(5)), [["hot", 77, "Já dura 5 min"]]);
  assert.deepEqual(texts(run([30, 60])), []);
});

test("sem temperatura não diz que nada esquentou", () => {
  const blind = run([5, null]).map((one) => ({ ...one, cpuTemp: null }));
  assert.equal(canWarn(blind), false);
  assert.equal(canWarn(run([5, 50])), true);
});

test("o CSV abre em colunas no Excel em português", () => {
  const [header, row, end] = csv(run([1, 50.25])).split("\r\n");
  assert.ok(header.startsWith("\ufeffQuando;Temperatura da placa, média (°C);"));
  assert.equal(row, "29/12/2026 20:00;50,3;51,3;60,0;70,0;;;10,0;40,0;50,0;50,0");
  assert.equal(end, "");
});

test("diz desde quando há leituras", () => {
  const minutes = run([5, 50]);
  assert.equal(since(minutes, start, "hora"), null);
  assert.match(since(minutes, start - 24 * HOUR, "dia")!, /20:00\.$/);
});

test("o exemplo tem o formato do arquivo", () => {
  for (const { hours } of Object.values(PERIODS)) {
    const text = demoHistory("cheio", hours);
    assert.equal(parse(text, null, 0).length, text.split("\n").length - 1);
  }
});
