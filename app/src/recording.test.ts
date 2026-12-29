import assert from "node:assert/strict";
import test from "node:test";
import { demoBeforeAfter, demoRecording, demoSessions } from "./demo.ts";
import {
  choose,
  curvePath,
  figures,
  frameScale,
  headlineOf,
  overTheTop,
  pairFor,
  recordings,
  rowsOf,
  scale,
  ticks,
  warnings,
} from "./recording.ts";

const rows = demoSessions("resumo").rows;
const [newer, older] = recordings(rows);
const both = () => demoBeforeAfter(older, newer);

test("a escala usa números redondos e no máximo quatro espaços", () => {
  assert.deepEqual(scale(0, 26), { bottom: 0, top: 30, lines: [0, 10, 20, 30] });
  assert.deepEqual(scale(58, 139), { bottom: 50, top: 150, lines: [50, 100, 150] });
  assert.deepEqual(scale(70, 70), { bottom: 70, top: 71, lines: [70, 71] });
  assert.deepEqual(scale(0, 0).lines, [0, 1]);
  for (const max of [3, 47, 999, 12_345]) assert.ok(scale(0, max).top >= max);
});

test("um engasgo enorme não achata o gráfico, e a tela conta", () => {
  const opened = demoRecording(newer);
  assert.equal(overTheTop(opened, frameScale(opened)), null);
  opened.stats.average_fps = 100;
  opened.frame_ms[5] = [5, 412.4];
  const range = frameScale(opened);
  assert.equal(range.top, 60);
  assert.equal(overTheTop(opened, range), "O quadro mais lento levou 412 ms e passou do gráfico.");
});

test("sem leitura vira buraco, nunca zero", () => {
  const range = scale(0, 100);
  assert.equal(curvePath([[0, 100], [5, null], [10, 0]], 10, range), "M0.0 0.0h0M1000.0 100.0h0");
  assert.equal(curvePath([[0, 50], [5, 50]], 10, range), "M0.0 50.0L500.0 50.0");
  assert.equal(curvePath([[0, null]], 10, range), "");
});

test("no máximo seis tempos embaixo do gráfico", () => {
  assert.deepEqual(ticks(300), [0, 60, 120, 180, 240, 300]);
  assert.deepEqual(ticks(60), [0, 15, 30, 45, 60]);
  for (const duration of [0.4, 7, 61, 299, 4000, 90_000]) {
    assert.ok(ticks(duration).length <= 6, String(duration));
  }
});

test("a média e até onde foi", () => {
  const opened = demoRecording(newer);
  assert.deepEqual(figures(opened, "cpu", true)[1], ["Temperatura", "160 °F", "até 169 °F"]);
  opened.stats.gpu_clock_mhz = null;
  assert.deepEqual(figures(opened, "gpu", false)[2], ["Velocidade", "—", "Sem leitura"]);
});

test("o antes e depois fala só de números", () => {
  const result = both();
  assert.deepEqual(headlineOf(result), {
    big: "+22",
    text: "Subiu de 109 para 131. O 1% mais lento foi de 84 para 101.",
  });
  const back = demoBeforeAfter(newer, older);
  assert.equal(headlineOf(back).big, "−22");
  assert.match(headlineOf(back).text, /^Caiu de 131 para 109\./);
  assert.deepEqual(rowsOf(result, false).map((row) => row.difference), [
    "20% a mais",
    "20% a mais",
    "20% a mais",
    "11 °C a mais",
  ]);
});

test("diferença pequena não vira ganho, e falta de leitura não vira conta", () => {
  const result = both();
  result.before.stats.average_fps = 129;
  result.change.average_fps = { difference: 2.3, percent: 1.8, verdict: "same" };
  result.after.stats.low_01pct_fps = result.change.low_01pct_fps = null;
  result.after.stats.gpu_temperature_c = null;
  assert.equal(headlineOf(result).big, "Quase igual");
  assert.match(headlineOf(result).text, /^Foi de 129 para 131\. Isso varia sozinho\./);
  const [average, , slowest, heat] = rowsOf(result, false);
  assert.equal(average.difference, "Quase igual");
  assert.deepEqual([slowest.after, slowest.difference], [{ text: "—", size: 0 }, "—"]);
  assert.deepEqual([heat.after.text, heat.difference], ["—", "—"]);
});

test("avisa o que estraga a comparação", () => {
  const result = both();
  assert.deepEqual(warnings(result), []);
  result.change.pc_changed = true;
  result.after.end = "game_closed";
  assert.equal(warnings(result).length, 2);
});

test("a gravação é comparada com a anterior do mesmo jogo", () => {
  const pair = [older.id, newer.id];
  assert.deepEqual(pairFor(rows, newer.id), pair);
  assert.deepEqual(pairFor(rows, older.id), pair);
  assert.equal(pairFor([newer], newer.id), null);
  assert.deepEqual(choose([1, 2], 0, 2), [2, 1]);
  assert.deepEqual(choose([1, 2], 1, 3), [1, 3]);
});
