import assert from "node:assert/strict";
import { test } from "node:test";
import { example } from "./demo.ts";
import {
  diskLabel,
  effort,
  format,
  readings,
  summarize,
  toPoint,
  trace,
  widen,
  type Point,
} from "./logic.ts";

const point = (t: number, gpuTemp: number | null): Point => ({
  t,
  gpuTemp,
  gpuUse: 0,
  cpuUse: 0,
  memUse: 0,
});
const summaryOf = (data: ReturnType<typeof example>) => summarize(data, [toPoint(data)], false);

test("sem leitura nunca vira zero", () => {
  assert.equal(format(null, "pct"), "—");
  assert.equal(format(0, "pct"), "0%");
  assert.equal(effort(null), "Sem leitura");
});

test("números em português e temperatura em °F", () => {
  assert.equal(format(6.14, "gb"), "6,1 GB");
  assert.equal(format(54, "temp"), "54 °C");
  assert.equal(format(54, "temp", true), "129 °F");
  assert.equal(format(54, "temp", false, true), "54");
});

test("estados do resumo", () => {
  assert.equal(summarize(null, [], false).state, "carregando");
  assert.equal(summarize(null, [], true).title[1], "os sensores.");
  assert.equal(summaryOf(example({ gpuTemp: null })).state, "semleitura");

  const ok = summaryOf(example({}));
  assert.equal(ok.state, "ok");
  assert.equal(ok.hint, "Sobram 62% de força. Pode abrir o jogo.");

  assert.equal(summaryOf(example({ gpuUse: 88 })).state, "atencao");
  assert.equal(summaryOf(example({ gpuUse: 97, gpuTemp: 95 })).state, "quente");
});

test("com pouca folga ou jogo aberto, não manda abrir o jogo", () => {
  assert.doesNotMatch(summaryOf(example({ gpuUse: 70 })).hint, /Pode abrir/);
  const playing = example({ gpuUse: 97 });
  playing.fps = { app: "jogo.exe", pid: 1, fps: 90, frame_time_ms: 11, low_1pct_fps: null };
  assert.match(summaryOf(playing).hint, /isso é normal/);
});

test("um pico curto não muda o estado", () => {
  const calm = Array.from({ length: 9 }, (_, i) => toPoint(example({ t: i * 1000 })));
  const spike = example({ t: 9000, gpuUse: 100 });
  assert.equal(summarize(spike, [...calm, toPoint(spike)], false).state, "ok");
});

test("mínimo e máximo ignoram falta de leitura", () => {
  let ranges = widen({}, readings(example({ gpuTemp: 54 })));
  ranges = widen(ranges, readings(example({ gpuTemp: null })));
  ranges = widen(ranges, readings(example({ gpuTemp: 41 })));
  assert.deepEqual(ranges["gpu.temp"], { min: 41, max: 54 });
  assert.equal(ranges["cpu.temp"], undefined);
});

test("a linha quebra onde faltou leitura e não inventa passado", () => {
  const points = [point(0, 50), point(1000, 51), point(2000, null), point(3000, 52), point(20000, 53)];
  const line = trace(points, (p) => p.gpuTemp, 60_000, 60, (value) => value);
  assert.equal(line.parts.length, 3);
  assert.deepEqual(line.last, [60, 53]);
  assert.ok(line.parts[0][0][0] >= 40);
});

test("nome dos discos", () => {
  assert.equal(diskLabel("0 C:"), "C:");
  assert.equal(diskLabel("1 D: E:"), "D: E:");
  assert.equal(diskLabel("2"), "Disco 2");
});
