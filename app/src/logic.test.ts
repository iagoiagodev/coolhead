import assert from "node:assert/strict";
import { test } from "node:test";
import { demoHour, example } from "./demo.ts";
import {
  answering,
  countToday,
  boardFacts,
  diskFacts,
  diskLabel,
  format,
  gpuNames,
  HOUR,
  needsService,
  partStatus,
  peak,
  readings,
  slowMemory,
  toPoint,
  trace,
  visible,
  widen,
  type Part,
  type Point,
} from "./logic.ts";

const point = (t: number, gpuTemp: number | null): Point => ({
  t,
  cpuTemp: null,
  gpuTemp,
  gpuUse: 0,
  cpuUse: 0,
  memUse: 0,
});
const statusOf = (part: Part, data: ReturnType<typeof example>) =>
  partStatus(part, data, [toPoint(data)], false);

test("sem leitura nunca vira zero", () => {
  assert.equal(format(null, "pct"), "—");
  assert.equal(format(0, "pct"), "0%");
});

test("números em português e temperatura em °F", () => {
  assert.equal(format(6.14, "gb"), "6,1 GB");
  assert.equal(format(54, "temp"), "54 °C");
  assert.equal(format(54, "temp", true), "129 °F");
  assert.equal(format(54, "temp", false, true), "54");
});

test("cada peça usa o próprio limite", () => {
  assert.deepEqual(statusOf("gpu", example({ gpuTemp: 76 })), { state: "ok", word: "Normal" });
  assert.equal(statusOf("gpu", example({ gpuTemp: 78 })).word, "Perto do limite");
  assert.equal(statusOf("gpu", example({ gpuTemp: 87 })).word, "Quente");
  // 78 °C ainda é normal para um processador de 90 °C.
  assert.equal(statusOf("cpu", example({ cpuTemp: 78 })).word, "Normal");
  assert.equal(statusOf("cpu", example({ cpuTemp: 90 })).word, "Quente");

  const unknown = example({ cpuTemp: 99 });
  unknown.cpu.temperature_max_c = null;
  assert.equal(statusOf("cpu", unknown).word, "Limite desconhecido");
});

test("sem leitura diz o motivo e uma peça não derruba a outra", () => {
  assert.equal(partStatus("cpu", null, [], false).state, "carregando");
  assert.equal(partStatus("cpu", null, [], true).state, "semleitura");
  const noGpu = example({ gpuTemp: null });
  assert.match(statusOf("gpu", noGpu).note!, /NVIDIA não respondeu/);
  noGpu.gpus[0].vendor = "amd";
  assert.match(statusOf("gpu", noGpu).note!, /AMD não respondeu/);
  noGpu.gpus[0].source = "driver";
  assert.match(statusOf("gpu", noGpu).note!, /não informa a temperatura/);
  noGpu.gpus = [];
  assert.match(statusOf("gpu", noGpu).note!, /Nenhuma placa/);

  const off = example({ cpuTemp: null, t: 60_000 });
  const points = [toPoint(example({ cpuTemp: null })), toPoint(off)];
  assert.equal(partStatus("cpu", off, points, false).canTurnOn, true);
  assert.equal(partStatus("gpu", off, points, false).word, "Fria");
  off.cpu.driver = "not_installed";
  assert.equal(partStatus("cpu", off, points, false).canTurnOn, true);
  off.cpu.driver = "needs_service";
  // Recém-aberto, o serviço ainda pode responder: não oferece o botão.
  assert.equal(partStatus("cpu", off, [toPoint(off)], false).state, "carregando");
});

test("esconde o sensor que o PC não tem e mantém o que parou", () => {
  const [main, integrated] = demoHour("duasplacas").at(-1)!.gpus;
  const data = example({});
  data.gpus = [main, integrated];
  const ids = (ranges = {}) =>
    visible(readings(data), ranges).flatMap((group) => group.rows.map((row) => row.id));
  assert.ok(ids().includes("gpu.rpm"));
  assert.ok(!ids().includes("gpu.fan"));
  assert.ok(ids().includes("gpu:intel.temp"));
  assert.ok(!ids().includes("gpu:intel.power"));
  const titles = visible(readings(data), {}).map((group) => group.title);
  assert.deepEqual(titles.slice(0, 2), [main.name, integrated.name]);
  // Já respondeu uma vez: continua na lista, sem número.
  assert.ok(ids({ "gpu.fan": { min: 20, max: 40 } }).includes("gpu.fan"));
  // A que falta com motivo também continua.
  assert.ok(ids().includes("fps"));
});

test("duas placas iguais têm nomes diferentes", () => {
  assert.deepEqual(gpuNames([{ name: "A" }, { name: "B" }, { name: "A" }]), ["A (1)", "B", "A (2)"]);
});

test("um pico curto não muda o estado", () => {
  const calm = Array.from({ length: 9 }, (_, i) => toPoint(example({ t: i * 1000 })));
  const spike = example({ t: 9000, gpuTemp: 95 });
  assert.equal(partStatus("gpu", spike, [...calm, toPoint(spike)], false).word, "Fria");
});

test("a máxima só fala em última hora quando há uma hora de leitura", () => {
  const temp = (p: Point) => p.gpuTemp;
  assert.deepEqual(peak([point(0, 50), point(60_000, 71), point(90_000, 60)], temp), {
    value: 71,
    period: "desde que abriu",
  });
  assert.equal(peak([point(0, 50), point(HOUR, 60)], temp)!.period, "na última hora");
  assert.equal(peak([point(0, null)], temp), null);
});

test("mínimo e máximo ignoram falta de leitura", () => {
  let ranges = widen({}, readings(example({ gpuTemp: 54, cpuTemp: null })));
  ranges = widen(ranges, readings(example({ gpuTemp: null, cpuTemp: null })));
  ranges = widen(ranges, readings(example({ gpuTemp: 41, cpuTemp: null })));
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

test("a Cunha para na esquerda e a linha vai da boca dela até Agora", () => {
  const trail = (seconds: number) =>
    trace(
      Array.from({ length: seconds }, (_, i) => point(i * 1000, 50)),
      (p) => p.gpuTemp,
      60_000,
      110,
      (value) => value,
      10,
    );
  for (const seconds of [61, 75, 90, 91, 200]) assert.deepEqual(trail(seconds).mouth, [10, 50]);
  // Com metade do tempo, ela ainda está no meio do caminho.
  const [x] = trail(31).mouth!;
  assert.ok(x > 55 && x < 65);
  assert.deepEqual(trail(31).last, [110, 50]);
  assert.equal(trail(0).mouth, null);
});

test("nome dos discos", () => {
  assert.equal(diskLabel("0 C:"), "C:");
  assert.equal(diskLabel("1 D: E:"), "D: E:");
  assert.equal(diskLabel("2"), "Disco 2");
});

test("longe do limite a peça está fria", () => {
  // Placa com limite de 83 °C: até 55 °C.
  assert.deepEqual(statusOf("gpu", example({ gpuTemp: 54 })), { state: "frio", word: "Fria" });
  assert.equal(statusOf("gpu", example({ gpuTemp: 60 })).state, "ok");
  assert.equal(statusOf("cpu", example({ cpuTemp: 45 })).word, "Frio");
});

test("o contador soma só o que teve leitura e zera no outro dia", () => {
  const all = answering(readings(example({})));
  assert.ok(answering(readings(example({ gpuTemp: null }))) < all);
  const today = countToday(null, 10, new Date(2026, 11, 27, 23, 59));
  assert.equal(countToday(today, 12, new Date(2026, 11, 27, 23, 59)).readings, 22);
  assert.equal(countToday(today, 12, new Date(2026, 11, 28)).readings, 12);
});

test("a linha passa da Cunha e não muda de forma quando chega outra leitura", () => {
  const wave = Array.from({ length: 4000 }, (_, i) => point(i * 1000, 50 + 10 * Math.sin(i / 60)));
  const draw = (seconds: number) =>
    trace(wave.slice(0, seconds), (p) => p.gpuTemp, HOUR, 910, (value) => value, 10);
  const [before, after] = [draw(3800), draw(3801)];
  assert.ok(before.parts[0][0][0] < 10);
  assert.equal(before.mouth![0], 10);
  assert.ok(Math.abs(before.mouth![1] - after.mouth![1]) < 0.2);
  // Uma leitura vale 0,25 px. O resto da linha só anda isso.
  const end = (line: typeof before, back: number) => line.parts[0].at(-back)!;
  assert.ok(Math.abs(end(before, 3)[0] - 0.25 - end(after, 4)[0]) < 1e-6);
  assert.equal(end(before, 3)[1], end(after, 4)[1]);
});

test("a saúde do disco diz o motivo quando falta", () => {
  const data = example({ t: 60_000 });
  const row = (id: string) =>
    readings(data).flatMap((group) => group.rows).find((row) => row.id === `disk.0 C:.${id}`);
  assert.equal(row("temp")!.value, 41);
  assert.equal(row("failing")!.text, "Sem aviso de falha");
  assert.deepEqual(diskFacts(data, 0, false).at(-1), ["Total gravado", "12,4 TB"]);
  assert.deepEqual(diskFacts(data, 1, false), []);

  const health = data.disks[0].health!;
  health.used_pct = null;
  assert.equal(row("used")!.reason, "o disco não informa");
  health.failing = true;
  assert.match(row("failing")!.text!, /Pode falhar/);

  data.disks[0].health = { ...health, state: "needs_service", temperature_c: null, failing: null };
  assert.equal(row("temp")!.reason, "ligue a leitura");
  assert.equal(row("failing"), undefined);
  assert.deepEqual(diskFacts(data, 0, false), [["Saúde", "Ligue a leitura"]]);
  data.disks[0].health = null;
  assert.equal(row("temp")!.reason, "esperando o disco");
});

test("a placa-mãe mostra o que respondeu ou o motivo", () => {
  const data = example({ t: 60_000 });
  const rows = () =>
    visible(readings(data), {}).find((group) => group.title === "Placa-mãe")?.rows ?? [];
  const texts = () => rows().map((row) => `${row.label}: ${format(row.value, row.unit)}`);
  assert.deepEqual(texts(), [
    "Ventoinha 1: 780 RPM",
    "Ventoinha 2: 1130 RPM",
    "Temperatura Sensor 1: 36 °C",
    "Tensão 3,3 V: 3,31 V",
  ]);
  assert.deepEqual(boardFacts(data)[0], ["Sensores", "Chip de exemplo"]);

  // Parada é zero de verdade. Sem leitura não é.
  data.board.fans = [{ name: "Ventoinha 1", value: 0 }, { name: "Ventoinha 2", value: null }];
  data.board.temperatures = data.board.voltages = [];
  assert.equal(texts()[0], "Ventoinha 1: 0 RPM");
  data.board = { state: "locked", chip: "Chip", temperatures: [], fans: [], voltages: [] };
  assert.deepEqual(rows().map((row) => [row.value, row.reason]), [[null, "bloqueada pela placa-mãe"]]);
  assert.deepEqual(boardFacts(data)[1], ["Leitura", "Bloqueada pela placa-mãe"]);
  data.board = { ...data.board, state: "portable", chip: null };
  assert.deepEqual(rows(), []);
  assert.deepEqual(boardFacts(null), []);
});

test("só oferece ligar a leitura quando falta e depois de esperar o serviço", () => {
  const data = example({ t: 60_000 });
  assert.equal(needsService(data, [toPoint(data)]), false);
  assert.equal(needsService(data, [point(0, 50), toPoint(data)]), true);
  data.fps_state = "ready";
  assert.equal(needsService(data, [point(0, 50), toPoint(data)]), false);
});

test("avisa da RAM lenta só quando é certo", () => {
  const module = (configured_speed: number | null, rated_speed: number | null) => ({ configured_speed, rated_speed });
  assert.deepEqual(slowMemory([module(2133, 3200), module(2133, 3200)]), { now: 2133, rated: 3200 });
  assert.equal(slowMemory([module(3200, 3200)]), null);
  assert.equal(slowMemory([module(2666, 2667)]), null);
  // Metade certa: a placa-mãe informou em MHz.
  assert.equal(slowMemory([module(1600, 3200)]), null);
  assert.equal(slowMemory([module(2133, 3200), module(2133, null)]), null);
  assert.equal(slowMemory([module(null, 3200)]), null);
  // Um pente mais lento segura o outro.
  assert.equal(slowMemory([module(2666, 3200), module(2666, 2666)]), null);
  assert.equal(slowMemory([]), null);
});
