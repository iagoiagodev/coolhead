import assert from "node:assert/strict";
import { test } from "node:test";
import {
  already,
  cardRange,
  endText,
  groupsOf,
  moment,
  problemText,
  TEXTS,
  valueText,
  type TweaksInfo,
  type TweakStatus,
} from "./tweaks.ts";

const status = (tweak: TweakStatus["tweak"], now: TweakStatus["now"], on = false): TweakStatus => ({
  tweak,
  now,
  on,
  changed: false,
});
const info: TweaksInfo = {
  items: [],
  entries: [],
  restore_point: null,
  card: {
    name: null,
    power: { min: 95_000, max: 110_000, step: 5000, suggested: 100_000 },
    clock: { min: 2175, max: 2790, step: 15, suggested: 2790 },
  },
  recovered: false,
};

test("mostra o valor em palavras", () => {
  assert.equal(valueText("modo-jogo", "missing"), "Padrão do Windows");
  assert.equal(valueText("modo-jogo", { number: 0 }), "Desligado");
  assert.equal(valueText("mouse", { mouse: [6, 10, 1] }), "Ligada");
  assert.equal(valueText("extensoes", { number: 1 }), "Escondido");
  assert.equal(valueText("ipv4", { number: 0x20 | 0x01 }), "IPv4 primeiro");
  assert.equal(valueText("ipv4", { number: 0x01 }), "Padrão do Windows");
  assert.equal(valueText("placa-energia", { number: 115_000 }), "115 W");
  assert.equal(valueText("placa-clock", { number: 2790 }), "2.790 MHz");
  assert.equal(valueText("placa-clock", "missing"), "Sem teto");
});

test("sabe o que já estava assim", () => {
  assert.equal(already(info, status("modo-jogo", { number: 1 })), true);
  assert.equal(already(info, status("modo-jogo", { number: 1 }, true)), false);
  assert.equal(already(info, status("modo-jogo", "missing")), false);
  assert.equal(already(info, status("animacoes", { number: 0 })), true);
  assert.equal(already(info, status("ipv4", "missing")), false);
  assert.equal(already(info, status("ipv4", { number: 0x21 })), true);
  // Aceleração desligada com limites diferentes de zero também é desligada.
  assert.equal(already(info, status("mouse", { mouse: [6, 10, 0] })), true);
  assert.equal(already(info, status("placa-energia", { number: 90_000 })), true);
  assert.equal(already(info, status("placa-clock", { number: 2500 })), true);
});

test("na placa só dá para escolher abaixo do valor de agora", () => {
  const power = (now: number) => cardRange(info, status("placa-energia", { number: now }));
  assert.equal(power(115_000)?.max, 110_000);
  assert.equal(power(105_000)?.max, 100_000);
  assert.equal(power(98_000)?.max, 95_000);
  assert.equal(power(98_000)?.suggested, 95_000);
  assert.equal(power(95_000), null);
  assert.equal(cardRange({ ...info, card: null }, status("placa-energia", { number: 1 })), null);
});

test("cada ajuste aparece em um nível só, e some se o PC não tem", () => {
  const items = Object.keys(TEXTS).map((tweak) => status(tweak as TweakStatus["tweak"], "missing"));
  const shown = (["recomendado", "avancado"] as const).flatMap((level) =>
    groupsOf(level, items).flatMap((group) => group.items),
  );
  assert.equal(shown.length, items.length);
  assert.deepEqual(new Set(shown), new Set(items));
  assert.ok(!groupsOf("avancado", []).some(({ id }) => id === "rede" || id === "placa"));
});

test("datas e resultado", () => {
  const today = new Date(2026, 11, 28, 21);
  const at = new Date(2026, 11, 22, 9, 30).getTime();
  assert.equal(moment(at, today), "22 dez, 09:30");
  const entry = { tweak: "mouse", before: "missing", after: "missing", at, until: at } as const;
  assert.equal(endText({ ...entry, state: "undone" }, today), "Desfeito em 22 dez, 09:30");
  assert.equal(endText({ ...entry, state: "ended" }, today), "Voltou fora do Coolhead");
  assert.equal(problemText({ kind: "done", failed: [] }, false), null);
  assert.match(problemText({ kind: "done", failed: ["mouse"] }, false)!, /Aceleração do mouse/);
  assert.match(problemText({ kind: "refused" }, true)!, /continua ligado/);
});
