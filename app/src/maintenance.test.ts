import assert from "node:assert/strict";
import { test } from "node:test";
import { cleanedText, sizeText, startupHint } from "./maintenance.ts";

test("mostra o tamanho em palavras curtas", () => {
  assert.equal(sizeText(0), "0 MB");
  assert.equal(sizeText(900), "Menos de 1 MB");
  assert.equal(sizeText(50 * 1024 ** 2), "50 MB");
  assert.equal(sizeText(3.14 * 1024 ** 3), "3,1 GB");
});

test("avisa quando desligar faz falta", () => {
  assert.equal(startupHint(String.raw`C:\Programa\OneDrive.exe`)[1], true);
  assert.equal(startupHint(String.raw`C:\Programa\lghub.exe`)[1], true);
  assert.equal(startupHint(String.raw`C:\Programa\musica.exe`)[1], false);
  assert.equal(startupHint(null)[1], false);
});

test("conta o que ficou na limpeza", () => {
  assert.equal(cleanedText({ bytes: 1024 ** 3, skipped: 0 }), "Pronto: 1 GB a menos no disco.");
  assert.match(cleanedText({ bytes: 0, skipped: 1 }), /^Nada foi apagado\. 1 item ficou/);
  assert.match(cleanedText({ bytes: 5, skipped: 2 }), /2 itens ficaram/);
});
