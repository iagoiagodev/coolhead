import assert from "node:assert/strict";
import { test } from "node:test";
import {
  already,
  cardProblem,
  cardRange,
  endText,
  groupsOf,
  moment,
  effectText,
  preview,
  problemText,
  recommended,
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
    offset: { min: 15, max: 90, step: 15, suggested: 45 },
    fan: { min: 40, max: 100, step: 5, suggested: 60 },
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

test("política que ninguém definiu não diz que está ligada", () => {
  for (const [tweak, on] of [
    ["entrega", 0],
    ["diagnostico", 1],
    ["atividades", 0],
    ["localizacao", 1],
    ["anuncios", 1],
  ] as const) {
    assert.equal(valueText(tweak, "missing"), "Sua escolha no Windows");
    assert.equal(already(info, status(tweak, "missing")), false, tweak);
    assert.equal(already(info, status(tweak, { number: on })), true, tweak);
  }
  // Valores ainda mais fechados também já estão assim.
  assert.equal(already(info, status("entrega", { number: 99 })), true);
  assert.equal(already(info, status("diagnostico", { number: 0 })), true);
  assert.equal(already(info, status("diagnostico", { number: 3 })), false);
  assert.equal(already(info, status("entrega", { number: 1 })), false);
});

test("marcar recomendados deixa de fora o que piora algo, o Avançado e o que já está assim", () => {
  const items = Object.keys(TEXTS).map((tweak) => status(tweak as TweakStatus["tweak"], "missing"));
  const list = recommended({ ...info, items });
  for (const id of ["gravacao", "localizacao", "animacoes", "ipv4", "placa-energia"] as const) {
    assert.ok(!list.includes(id), id);
  }
  assert.ok(list.includes("entrega") && list.includes("modo-jogo") && list.includes("anuncios"));
  const done = [status("mouse", { mouse: [0, 0, 0] }), status("modo-jogo", { number: 1 }, true)];
  assert.deepEqual(recommended({ ...info, items: done }), []);
});

test("a prévia parte do valor real do PC", () => {
  const mouse = preview(info, status("mouse", { mouse: [6, 10, 1] }));
  assert.deepEqual(mouse, { same: false, on: false, before: { mouse: [6, 10, 1] }, after: { mouse: [0, 0, 0] } });
  assert.equal(preview(info, status("extensoes", { number: 0 })).same, true);
  const entry = { tweak: "atividades", before: "missing", after: { number: 0 }, at: 1, state: "on", until: null } as const;
  const on = preview({ ...info, entries: [entry] }, status("atividades", { number: 0 }, true));
  assert.deepEqual(on, { same: false, on: true, before: "missing", after: { number: 0 } });
  assert.notEqual(effectText("atividades", on.before), effectText("atividades", on.after));
  assert.deepEqual(preview(info, status("placa-energia", { number: 115_000 }), 95_000).after, { number: 95_000 });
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

test("clock a mais e ventoinha: só partem do de fábrica e contam por que acabaram", () => {
  assert.equal(cardRange(info, status("placa-nucleo", "missing"))?.max, 90);
  assert.equal(cardRange(info, status("placa-ventoinha", "missing"))?.min, 40);
  assert.equal(valueText("placa-nucleo", "missing"), "De fábrica");
  assert.equal(valueText("placa-nucleo", { number: 45 }), "+45 MHz");
  assert.equal(valueText("placa-nucleo", { number: 0 }), "Menos que o de fábrica");
  assert.equal(valueText("placa-ventoinha", { number: 60 }), "Fixa em 60%");
  for (const id of ["placa-nucleo", "placa-ventoinha"] as const) {
    assert.equal(already(info, status(id, "missing")), false);
    assert.equal(already(info, status(id, { number: 50 })), true, "outro programa já mexe");
    assert.ok(!recommended({ ...info, items: [status(id, "missing")] }).length);
  }
  const entry = { tweak: "placa-nucleo", before: "missing", after: { number: 45 }, at: 1, until: 2, state: "ended" } as const;
  const today = new Date();
  const ends = (["closed", "hot", "card", "other", "slept", "restarted"] as const).map((why) => endText({ ...entry, why }, today));
  assert.equal(new Set(ends).size, 6);
  assert.match(endText({ ...entry, why: "hot" }, today), /limite de calor/);
  assert.equal(endText(entry, today), "Voltou ao de fábrica");
  assert.match(problemText({ kind: "unstable" }, false)!, /valor menor/);
});

test("cada ajuste aparece em um nível só, e some se o PC não tem", () => {
  const items = Object.keys(TEXTS).map((tweak) => status(tweak as TweakStatus["tweak"], "missing"));
  const shown = (["recomendado", "avancado"] as const).flatMap((level) =>
    groupsOf(level, items).flatMap((group) => group.items),
  );
  assert.equal(shown.length, items.length);
  assert.deepEqual(new Set(shown), new Set(items));
  assert.deepEqual(groupsOf("avancado", []).map(({ id }) => id), ["placa"]);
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

test("sem uma placa que dê para mexer, a tela explica o motivo", () => {
  const both = [status("placa-energia", { number: 115_000 }), status("placa-clock", "missing")];
  assert.equal(cardProblem({ ...info, items: both }), null);
  assert.match(cardProblem({ ...info, items: [], card: null, no_card: "none" })!, /placas NVIDIA/);
  assert.match(cardProblem({ ...info, items: [], card: null, no_card: "many" })!, /mais de uma/);
  assert.equal(cardProblem({ ...info, items: [both[0]] }), "Esta placa não deixa mudar o teto de clock.");
});

test("os ajustes da placa não prometem desempenho", () => {
  for (const id of ["placa-energia", "placa-clock"] as const) {
    assert.match(TEXTS[id].about, /menos calor, consumo e barulho/);
    assert.match(TEXTS[id].expect, /Pode perder um pouco de desempenho\. Vale até reiniciar o PC/);
  }
});
