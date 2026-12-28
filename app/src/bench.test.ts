import assert from "node:assert/strict";
import { test } from "node:test";
import {
  axis,
  bestText,
  changeSentence,
  changeText,
  chartPath,
  chartTop,
  details,
  deviceName,
  duration,
  duringTest,
  endText,
  history,
  isRecord,
  liveFrames,
  liveValue,
  savedFrames,
  portrait,
  progress,
  remaining,
  when,
} from "./bench.ts";
import { demoOutcomes } from "./demo.ts";

const today = new Date(2026, 11, 27, 20, 0);
const at = (month: number, day: number, year = 2026) => new Date(year, month - 1, day, 19, 32).getTime();
const [cpu, gpu, memory, disk] = demoOutcomes(at(12, 27), 1);
const [, oldGpu] = demoOutcomes(at(12, 12), 0.96);

test("só compara a mesma peça e a mesma versão", () => {
  const other = { ...oldGpu, version: 0 };
  assert.deepEqual(history([gpu, cpu, oldGpu], "gpu"), [gpu, oldGpu]);
  assert.deepEqual(history([gpu, other], "gpu"), [gpu]);
  assert.deepEqual(history([], "gpu"), []);
});

test("diferença pequena não vira ganho", () => {
  assert.equal(changeText(gpu, oldGpu), "4% a mais");
  assert.equal(changeText(oldGpu, gpu), "4% a menos");
  assert.equal(changeText(gpu, { ...gpu, average_fps: 94 } as typeof gpu), "Sem diferença");
  assert.equal(changeText(gpu, undefined), "Primeiro teste");
  const slower = { ...disk, read_mb_s: 2800 } as typeof disk;
  assert.equal(changeText(slower, disk), "Sem diferença");
  assert.equal(changeText({ ...disk, read_mb_s: 1575 } as typeof disk, disk), "50% a menos");
  assert.equal(changeSentence(gpu, oldGpu, today), "4 FPS a mais que em 12 dez");
  assert.equal(
    changeSentence(gpu, { ...oldGpu, id: at(12, 27) }, today),
    "4 FPS a mais que hoje, 19:32",
  );
});

test("datas e tempos", () => {
  assert.equal(when(at(12, 27), today), "hoje, 19:32");
  assert.equal(when(at(3, 5), today), "5 mar");
  assert.equal(when(at(3, 5, 2025), today), "5 mar 2025");
  assert.deepEqual([1, 21, 60, 172].map(duration), ["5 s", "25 s", "1 min", "3 min"]);
  assert.equal(remaining(61), "falta 1 min");
  assert.equal(remaining(130), "faltam 2 min");
  assert.equal(progress(97, 172), "1 de 3 min");
  assert.equal(progress(9.8, 21), "9 de 21 s");
});

test("nome curto das peças", () => {
  const pc = { ...cpu.pc, cpu: "13th Gen Intel(R) Core(TM) i5-13400F" };
  assert.equal(deviceName("cpu", cpu.pc, null), "Ryzen 5 5600");
  assert.equal(deviceName("cpu", pc, null), "Core i5-13400F");
  assert.equal(deviceName("gpu", cpu.pc, null), "GeForce RTX 4060");
  assert.equal(deviceName("memory", cpu.pc, null), "16 GB, 3200 MT/s");
  assert.equal(deviceName("disk", cpu.pc, null), "");
});

test("sem sensor aparece o motivo, nunca zero", () => {
  assert.deepEqual(duringTest(cpu, false), ["Até 78 °C", "4,45 GHz, 74 W"]);
  assert.deepEqual(duringTest(gpu, true), ["Até 154 °F", "2.715 MHz, 112 W"]);
  assert.deepEqual(duringTest({ ...cpu, temperature_c: null, power_w: null }, false), [
    "—",
    "4,45 GHz, sem temperatura",
  ]);
  assert.deepEqual(duringTest({ ...cpu, temperature_c: null, clock_mhz: null, power_w: null }, false), [
    "—",
    "Sem temperatura",
  ]);
  assert.deepEqual(details(memory, undefined, false), [
    ["Tempo de resposta", "78 ns", ""],
    ["Temp. máxima", "—", "Sem sensor"],
  ]);
  assert.deepEqual(details(disk, undefined, false)[1], ["Temp. máxima", "—", "Sem leitura"]);
  assert.deepEqual(details(gpu, oldGpu, false)[1], ["1% mais lento", "71 FPS", "Antes 68 FPS"]);
});

test("a cena mostra FPS e guarda ms", () => {
  assert.equal(liveValue({ phase: "scene", value: 10 }).text, "100");
  assert.equal(liveValue({ phase: "scene", value: null }).text, "—");
  assert.equal(liveValue({ phase: "speed", value: 38.44 }).text, "38,4");
});

test("tempo por quadro em ms, ou o motivo de faltar", () => {
  const values = (frames: ReturnType<typeof liveFrames>) => frames.items.map(([, value]) => value);
  const now = liveFrames({ phase: "scene", value: 1000 / 94, frame_ms: { average: 10.52, max: 1014.2 } });
  assert.deepEqual(values(now), ["10,6 ms", "10,5 ms", "1.014,2 ms"]);
  assert.equal(now.missing, null);
  const early = liveFrames({ phase: "preparing", value: null, frame_ms: null });
  assert.deepEqual(values(early), ["—", "—", "—"]);
  assert.match(early.missing!, /Preparando/);
  assert.deepEqual(values(savedFrames({ ...gpu, average_fps: 96, worst: [11, 14.2] } as typeof gpu)!), [
    "10,4 ms",
    "14,2 ms",
  ]);
  const old = savedFrames({ ...gpu, worst: [] })!;
  assert.equal(values(old)[1], "—");
  assert.ok(old.missing);
  assert.equal(savedFrames(cpu), null);
});

test("escala e traço do gráfico", () => {
  assert.equal(chartTop([10.9, 14.4]), 20);
  assert.equal(chartTop([5530]), 6000);
  assert.equal(chartTop([9.9]), 20);
  assert.equal(chartTop([]), 1);
  assert.equal(axis(10, "gpu"), "10 ms");
  assert.equal(axis(3000, "cpu"), "3.000");
  assert.equal(chartPath([0, 10], 3, 10, 100, 50), "M0.0 50.0L50.0 0.0");
});

test("diz por que o teste não acabou", () => {
  assert.equal(endText({ kind: "finished" }), null);
  assert.match(endText({ kind: "too_hot", part: "gpu" })!, /placa de vídeo chegou no limite/);
  assert.match(endText({ kind: "failed", part: "disk", reason: "falta espaço" })!, /disco.*falta espaço/);
});

test("recorde só com resultado anterior e ganho acima da variação", () => {
  assert.equal(isRecord(gpu, [gpu]), false);
  assert.equal(isRecord(gpu, [gpu, oldGpu]), true);
  assert.equal(isRecord(oldGpu, [gpu, oldGpu]), false);
  const tie = { ...oldGpu, average_fps: 95 } as typeof gpu;
  assert.equal(isRecord(gpu, [gpu, tie]), false);
  assert.equal(isRecord(gpu, [gpu, { ...oldGpu, device: "Outra placa" }]), false);
  assert.equal(isRecord(gpu, history([gpu, { ...oldGpu, version: 0 }], "gpu")), false);
  assert.equal(bestText(gpu, [gpu, oldGpu]), "O melhor dos 2 testes desta placa");
  assert.equal(bestText(oldGpu, [gpu, oldGpu]), "O melhor desta placa é 96 FPS");
  const ten = Array.from({ length: 10 }, (_, i) => ({ ...oldGpu, id: gpu.id - i }));
  assert.equal(bestText(ten[0], ten), "Teste nº 10 desta placa.");
});

test("o retrato só aparece com quadros medidos e separa os lentos", () => {
  assert.equal(portrait([], 136), null);
  const even = portrait(Array(144).fill(8), 636)!;
  assert.equal(even.normal.split("M").length - 1, 144);
  assert.equal(even.slow, "");
  const spiky = portrait(Array.from({ length: 144 }, (_, i) => (i === 70 ? 30 : 8)), 636)!;
  assert.equal(spiky.slow.split("M").length - 1, 1);
});
