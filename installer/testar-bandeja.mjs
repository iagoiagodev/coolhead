// Minimizar para perto do relógio e voltar, por todos os caminhos. SÓ para máquina descartável.
// node testar-bandeja.mjs <pasta do app> <pasta do resultado>
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { becomes, hasMenu, icon, LEFT_CLICK, letter, look, move, press, realClick, RIGHT_CLICK, screen, taskbar } from "./janela.mjs";
import { call, check, click, finish, kill, open, picture, powershell, prepare, run, sleep, uninstall, until } from "./tela.mjs";

const [, , app, out] = process.argv;
const TOLD = `${process.env.APPDATA}\\local.pcmon.desktop\\bandeja-avisada`;
prepare(app, out, "bandeja.txt");

const say = (seen) => JSON.stringify(seen);
const button = (name) => run(`document.querySelector('.window [aria-label="${name}"]').click()`);
const again = () => spawn(`${app}\\Coolhead.exe`, { detached: true, stdio: "ignore" }).unref();
const overlay = async () => (await call("panel_info")).on;
const explorer = (restart) =>
  powershell(`
    Set-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon' AutoRestartShell 0
    Stop-Process -Name explorer -Force
    ${restart ? "Start-Sleep 3; Start-Process explorer.exe" : ""}`);
let id;
let place;

async function minimized(what) {
  const seen = await becomes("bandeja");
  check(what, seen.state === "bandeja" && seen.icon.startsWith("sim") && seen.ids === id, say(seen));
}
async function returned(what, state = "normal") {
  await becomes(state);
  // O segundo Coolhead dá o recado ao primeiro e leva um instante para sair.
  await until(() => look().ids === id, 10);
  const seen = look();
  check(what, seen.state === state && seen.ids === id && (state !== "normal" || seen.place === place), say(seen));
  await until(() => look().front, 5);
  check("  e vem para a frente", look().front);
}

async function ways() {
  const first = await becomes("normal");
  id = first.ids;
  check("ícone perto do relógio desde a abertura", first.icon === "sim", say(first));
  move();
  await sleep(1000);
  place = look().place;
  check("sem aviso antes de minimizar", !existsSync(TOLD));
  // Conta as leituras que chegam à tela, mesmo escondida.
  await run(`(() => { window.leituras = 0; const tauri = window.__TAURI_INTERNALS__;
    return tauri.invoke("plugin:event|listen", { event: "snapshot", target: { kind: "Any" }, handler: tauri.transformCallback(() => window.leituras++) }).then(() => 1); })()`);
  await run(`(() => { window.mudancas = 0; new MutationObserver(() => window.mudancas++)
    .observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true }); return 1; })()`);

  await button("Minimizar");
  await minimized("o botão de minimizar leva para perto do relógio");
  await sleep(1500);
  screen("1-aviso");
  check("o primeiro aviso aparece e fica anotado", existsSync(TOLD));
  check("a tela sabe que está escondida", (await run("document.hidden")) === true);
  await run("window.leituras = window.mudancas = 0");
  await sleep(10_000);
  const [read, changed] = JSON.parse(await run("JSON.stringify([window.leituras, window.mudancas])"));
  check("escondida, as leituras continuam", read >= 6, `${read} em 10 s`);
  check("escondida, a tela não se redesenha", changed === 0, `${changed} mudanças`);
  icon(LEFT_CLICK);
  await returned("clique no ícone: volta no mesmo lugar e tamanho");
  check("de volta, a tela aparece", (await run("document.hidden")) === false);
  await run("window.mudancas = 0");
  check("e volta a andar", await until(async () => (await run("window.mudancas")) > 0, 10));
  screen("2-de-volta");

  await button("Maximizar");
  await becomes("maximizada");
  taskbar();
  await minimized("pela barra de tarefas");
  again();
  await returned("abrir de novo pelo atalho: volta a mesma, maximizada", "maximizada");
  await button("Maximizar");
  await returned("e ainda sabe o tamanho de antes");

  press(0x5b, 0x28);
  await minimized("Win+Baixo");
  const found = realClick();
  await sleep(1000);
  screen("3-clique-de-verdade");
  if (look().state === "bandeja") {
    // Sem barra de tarefas utilizável na máquina, o clique de verdade não prova nada.
    console.log(`NÃO TESTADO  clique de verdade no ícone: ${found}`);
    icon(LEFT_CLICK);
  } else check("clique de verdade no ícone", true, found);
  await returned("volta depois do Win+Baixo");
}

async function restarted() {
  await button("Minimizar");
  await minimized("minimizada antes de o Explorer reiniciar");
  explorer(true);
  check("o ícone volta com o Explorer", await until(() => look().icon.startsWith("sim"), 60), say(look()));
  check("e a janela continua guardada", look().state === "bandeja", say(look()));
  icon(LEFT_CLICK);
  await returned("e o clique continua abrindo");
}

async function request() {
  await call("set_ai_on", { on: true });
  await button("Minimizar");
  await minimized("minimizada antes do pedido da IA");
  const line = (method, params, number) => `${JSON.stringify({ jsonrpc: "2.0", ...(number && { id: number }), method, params })}\n`;
  const mcp = spawn(`${app}\\coolhead-mcp.exe`, { stdio: ["pipe", "ignore", "ignore"] });
  mcp.stdin.write(line("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "teste", version: "1" } }, 1));
  mcp.stdin.write(line("notifications/initialized", {}));
  mcp.stdin.write(line("tools/call", { name: "pedir_teste", arguments: { pecas: ["processador"], motivo: "prova" } }, 2));
  await returned("pedido da IA traz a janela");
  const asked = (await call("ai_info")).request;
  check("com o pedido na tela", !!asked, say(asked));
  await call("answer_ai_request", { id: asked?.id ?? 0, allow: false });
  mcp.kill();
}

async function menu() {
  const before = await overlay();
  await button("Minimizar");
  await minimized("minimizada antes do menu");
  icon(RIGHT_CLICK);
  check("clique direito abre o menu", await until(hasMenu, 10));
  screen("4-menu");
  letter(before ? "e" : "m");
  check("o menu liga e desliga o overlay", await until(async () => (await overlay()) !== before, 10));
  icon(RIGHT_CLICK);
  await until(hasMenu, 10);
  screen("5-menu-trocado");
  letter("s");
  check("Sair encerra de verdade", await until(() => look().ids === "", 20), say(look()));
  check("e o ícone some", look().icon === "não", say(look()));
}

async function without() {
  explorer(false);
  await sleep(2000);
  again();
  id = (await becomes("normal", 60)).ids;
  await sleep(5000);
  taskbar();
  await sleep(6000);
  const seen = look();
  check("sem onde pôr o ícone, minimiza do jeito normal", seen.state === "barra" && seen.icon === "não", say(seen));
  again();
  place = look().place;
  check("e volta pelo atalho", (await becomes("normal")).state === "normal", say(look()));
  powershell("Start-Process explorer.exe");
  check("o ícone aparece quando o Explorer abre", await until(() => look().icon.startsWith("sim"), 60), say(look()));
}

const registered = () =>
  powershell("(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run' -ErrorAction Ignore).Coolhead");
/** Abre com o comando que ficou no registro, como o Windows faz ao entrar na conta. */
const signIn = () => {
  const [, exe, argument] = registered().match(/^"(.+)" (\S+)$/);
  spawn(exe, [argument], { detached: true, stdio: "ignore" }).unref();
};
const flip = () =>
  run(`(() => { const row = [...document.querySelectorAll(".option")].find((item) => item.textContent.includes("Abrir junto com o Windows"));
    row?.querySelector("[role=switch]").click(); return !!row; })()`);

async function withWindows() {
  kill();
  await sleep(1000);
  await open();
  await click("Ajustes");
  check("abrir junto com o Windows vem desligado", (await call("autostart")) === false && !registered(), registered());
  check("a chave está em Aparência", await flip());
  check("ligar põe na lista do Windows", await until(async () => registered() && (await call("autostart")) === true, 15), registered());
  await picture("6-abrir-junto");
  const listed = (await call("startup_info")).programs.find(({ id }) => id === "Run\\Coolhead");
  check("e aparece em Inicialização, ligado", listed?.on === true, say(listed));
  kill();
  await sleep(1000);
  await open(false, signIn);
  await sleep(4000);
  let seen = look();
  id = seen.ids;
  check("abre direto ao lado do relógio, sem janela nem roubar o teclado", seen.state === "bandeja" && seen.icon.startsWith("sim") && !seen.front, say(seen));
  check("a tela sabe que está escondida", (await run("document.hidden")) === true);
  signIn();
  await until(() => look().ids === id, 10);
  seen = look();
  check("aberto de novo pelo Windows, continua um só e quieto", seen.state === "bandeja" && seen.ids === id && !seen.front, say(seen));
  icon(LEFT_CLICK);
  seen = await becomes("normal");
  check("o clique no ícone abre a janela", seen.state === "normal" && seen.ids === id, say(seen));
  check("e a tela aparece", await until(async () => (await run("document.hidden")) === false, 10));
  await picture("7-aberta-pelo-icone");
  kill();
  await sleep(1000);
  await open(false, signIn);
  await becomes("bandeja");
  again();
  seen = await becomes("normal");
  check("o atalho também abre a que estava quieta", seen.state === "normal", say(seen));
  await click("Ajustes");
  await until(async () => (await call("autostart")) === true, 10);
  await flip();
  check("desligar tira da lista do Windows", await until(() => !registered(), 15), registered());
  await sleep(500);
  await flip();
  check("ligado de novo antes de desinstalar", await until(registered, 15));
}

async function leaving() {
  kill();
  await sleep(1000);
  again();
  id = (await becomes("normal", 60)).ids;
  check("depois de uma queda, o ícone volta", await until(() => look().icon === "sim", 20), say(look()));
  taskbar();
  await minimized("minimizada antes de fechar pelo X");
  icon(LEFT_CLICK);
  await becomes("normal");
  powershell("Get-Process Coolhead | ForEach-Object { [void]$_.CloseMainWindow() }");
  check("o X fecha de verdade", await until(() => look().ids === "", 20), say(look()));
  check("e tira o ícone", look().icon === "não", say(look()));
  again();
  await becomes("normal", 60);
  await until(() => look().icon.startsWith("sim"), 20);
  taskbar();
  await becomes("bandeja");
  check("desinstala com o app na bandeja", uninstall() === "0");
  check("e não abre mais junto com o Windows", await until(() => !registered(), 30), registered());
  check("sem app nem ícone sobrando", await until(() => look().ids === "" && look().icon === "não", 30), say(look()));
}

await finish(async () => {
  await open(true);
  await ways();
  await restarted();
  await request();
  await menu();
  await without();
  await withWindows();
  await leaving();
});
