import assert from "node:assert/strict";
import { mock, test } from "node:test";
import { EATING_MS, MAX_WAIT_MS, READ_MS, startWelcome } from "./opening.ts";

function start() {
  mock.timers.enable({ apis: ["setTimeout"] });
  const seen: string[] = [];
  const welcome = startWelcome(
    () => seen.push("pronto"),
    () => seen.push("entrou"),
  );
  return { welcome, seen };
}

test("as boas-vindas entram no app sozinhas, uma vez, com tempo de ler", (t) => {
  t.after(() => mock.timers.reset());
  const { welcome, seen } = start();
  mock.timers.tick(4000);
  assert.deepEqual(seen, []);
  welcome.found(false);
  mock.timers.tick(EATING_MS);
  assert.deepEqual(seen, ["pronto"]);
  mock.timers.tick(READ_MS - 1);
  welcome.found(false);
  assert.deepEqual(seen, ["pronto"]);
  mock.timers.tick(1);
  mock.timers.tick(MAX_WAIT_MS * 2);
  assert.deepEqual(seen, ["pronto", "entrou"]);
  assert.ok(READ_MS >= 1000 && READ_MS <= 1500);
});

test("uma peça que não responde não prende a pessoa nas boas-vindas", (t) => {
  t.after(() => mock.timers.reset());
  const { seen } = start();
  mock.timers.tick(MAX_WAIT_MS * 3);
  assert.deepEqual(seen, ["entrou"]);
});

test("quem clica antes não entra de novo depois", (t) => {
  t.after(() => mock.timers.reset());
  const { welcome, seen } = start();
  welcome.found(true);
  mock.timers.tick(0);
  assert.deepEqual(seen, ["pronto"]);
  welcome.stop();
  welcome.found(true);
  mock.timers.tick(MAX_WAIT_MS * 2);
  assert.deepEqual(seen, ["pronto"]);
});
