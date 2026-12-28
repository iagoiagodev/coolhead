import assert from "node:assert/strict";
import { test } from "node:test";
import { demoPanel } from "./demo.ts";
import { gameNotice, hotkeyNames, pressedHotkey, setLayout, withMetric } from "./panel.ts";

test("cada estilo guarda a sua lista", () => {
  const { config } = demoPanel("showing");
  const changed = withMetric(config, "cpu_clock", true);
  assert.ok(changed.items.compact.includes("cpu_clock"));
  assert.deepEqual(changed.items.line, config.items.line);
  assert.ok(!withMetric(changed, "cpu_clock", false).items.compact.includes("cpu_clock"));
});

test("a situação só vale para o jogo dela", () => {
  const game = { path: "a", name: "A", on: true, protected: false, game: true };
  const status = { situation: "failed", game: "A", path: "a" } as const;
  assert.equal(gameNotice(game, status).text, "Não abriu");
  assert.equal(gameNotice({ ...game, path: "b" }, status).text, "Ligado");
  assert.equal(gameNotice({ ...game, on: false }, status).text, "Desligado");
  assert.equal(gameNotice({ ...game, on: false, protected: true }, status).text, "Tem anti-cheat");
  const showing = { ...status, situation: "showing" } as const;
  assert.equal(gameNotice(game, showing).text, "Aparecendo agora");
  const window = { name: "A", from_game: true, no_fps: null };
  assert.match(gameNotice(game, showing, window).text, /Por cima do jogo/);
});

test("lê e escreve as teclas", () => {
  const keys = { ctrlKey: true, altKey: true, shiftKey: false };
  assert.equal(pressedHotkey({ ...keys, keyCode: 17 }), null);
  const hotkey = pressedHotkey({ ...keys, keyCode: 117 });
  assert.deepEqual(hotkeyNames(hotkey!), ["Ctrl", "Alt", "F6"]);
  assert.deepEqual(hotkeyNames({ ctrl: false, alt: false, shift: true, key: 100 }), [
    "Shift",
    "Num 4",
  ]);
  const name = (key: number) => hotkeyNames({ ctrl: true, alt: false, shift: false, key })[1];
  assert.deepEqual([187, 189, 107, 194, 38, 179, 186].map(name), [
    "+",
    "-",
    "Num +",
    "Num .",
    "Seta para cima",
    "Tocar ou pausar",
    "Ç",
  ]);
  setLayout({ 186: ";" });
  assert.equal(name(186), ";");
  assert.equal(name(234), "Tecla 234");
});
