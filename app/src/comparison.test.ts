import assert from "node:assert/strict";
import test from "node:test";
import { compare, place, resultText, shortResult, testNumber, type Measure, type Test } from "./comparison.ts";

const side = (fps: number[], low: (number | null)[] = [80, 80, 80]): Measure[] =>
  fps.map((average_fps, index) => ({
    average_fps,
    low_1pct_fps: low[index],
    low_01pct_fps: null,
    gpu_celsius: null,
  }));
const make = (without: Measure[], after: Measure[]): Test => ({
  id: 1,
  subject: { kind: "game-mode" },
  game: { name: "Jogo", path: null },
  with_first: false,
  without,
  with: after,
});

test("só há diferença com os lados separados", () => {
  const apart = make(side([117, 118, 119], [82, 84, 86]), side([128, 126, 127], [90, 92, 94]));
  assert.equal(compare(apart, "average_fps")?.gain, 9);
  assert.equal(resultText(apart), "Subiu de 118 para 127. O 1% mais lento foi de 84 para 92.");
  assert.equal(shortResult(apart), "+9 FPS");
  const mixed = make(side([116, 118, 120]), side([117, 119, 121]));
  assert.equal(compare(mixed, "average_fps")?.gain, null);
  assert.equal(resultText(mixed), "Foi 118 sem e 119 com. O jogo já varia 4 FPS de um teste para outro.");
  // Encostados também se misturam.
  assert.equal(compare(make(side([1, 2, 3]), side([3, 4, 5])), "average_fps")?.gain, null);
});

test("piorar aparece como piora", () => {
  const worse = make(side([100, 101, 102]), side([90, 91, 92]));
  assert.equal(shortResult(worse), "-10 FPS");
  assert.match(resultText(worse), /^Caiu de 101 para 91\. No 1% mais lento, sem diferença\./);
});

test("separados por menos de 1 FPS é sem diferença", () => {
  const near = make(side([100, 100.1, 100.2]), side([100.3, 100.4, 100.45]));
  assert.equal(shortResult(near), "Sem diferença");
});

test("faltando uma leitura, não há comparação", () => {
  const missing = make(side([1, 2, 3], [80, null, 80]), side([1, 2, 3]));
  assert.equal(compare(missing, "low_1pct_fps"), null);
  assert.equal(compare(missing, "gpu_celsius"), null);
});

test("diferença pequena fica perto na linha", () => {
  const compared = compare(make(side([99, 100, 101]), side([103, 104, 105])), "average_fps")!;
  const x = place(compared, "average_fps");
  assert.ok(x(104) - x(100) < 0.11);
  assert.ok(x(99) > 0 && x(105) < 1);
});

test("conta os testes de 1 a 6", () => {
  assert.equal(testNumber(make([], [])), 1);
  assert.equal(testNumber(make(side([1, 2, 3]), side([1, 2]))), 6);
});
