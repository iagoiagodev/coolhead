// Usa a aba Otimizações do Coolhead instalado como uma pessoa usaria e confere no Windows o que mudou.
// SÓ para máquina descartável com Windows 11: muda ajustes e cria ponto de restauração.
// node testar-ajustes.mjs <pasta do app> <pasta do resultado>
import { execFileSync, spawn } from "node:child_process";
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";

if (!process.env.GITHUB_ACTIONS) throw Error("só roda numa máquina descartável do GitHub Actions");
const [, , app, out] = process.argv;
const RECORD = `${process.env.APPDATA}\\local.pcmon.desktop\\ajustes.json`;
const PORT = 9222;
let bad = 0;
mkdirSync(out, { recursive: true });

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
function check(what, ok, detail = "") {
  if (!ok) bad++;
  const line = `${ok ? "ok   " : "FALHA"}  ${what}  ${detail}`;
  console.log(line);
  appendFileSync(`${out}/ajustes.txt`, `${line}\n`);
}
async function until(test, seconds) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(500)) {
    const value = await test();
    if (value) return value;
  }
  return null;
}

// Lê sem passar pelo código do Coolhead.
const powershell = (command) =>
  execFileSync("powershell.exe", ["-NoProfile", "-Command", command], { encoding: "utf8" }).trim();
const settings = () =>
  JSON.parse(
    powershell(`
      function Get-Value($Path, $Name) { (Get-ItemProperty "HKCU:\\$Path" -ErrorAction Ignore).$Name }
      $mouse = 'Control Panel\\Mouse'
      ConvertTo-Json @{
        jogo = Get-Value 'Software\\Microsoft\\GameBar' 'AutoGameModeEnabled'
        gravacao = Get-Value 'Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR' 'HistoricalCaptureEnabled'
        mouse = "$(Get-Value $mouse 'MouseThreshold1') $(Get-Value $mouse 'MouseThreshold2') $(Get-Value $mouse 'MouseSpeed')"
        janela = Get-Value 'Software\\Microsoft\\DirectX\\UserGpuPreferences' 'DirectXUserGlobalSettings'
      }`),
  );
const same = (what, expected) => {
  const now = settings();
  check(what, isDeepStrictEqual(now, expected), JSON.stringify(now));
};
const points = () =>
  Number(powershell("@(Get-ComputerRestorePoint | Where-Object Description -like 'Coolhead*').Count"));

let page;
async function open(first) {
  spawn(`${app}\\Coolhead.exe`, { detached: true, stdio: "ignore" }).unref();
  const target = await until(async () => {
    try {
      const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      return list.find((item) => item.type === "page" && item.url.includes("tauri.localhost"));
    } catch {
      return null;
    }
  }, 120);
  if (!target) throw Error("a janela do Coolhead não abriu");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = ({ data }) => {
    const { id, result } = JSON.parse(data);
    waiting.get(id)?.(result);
    waiting.delete(id);
  };
  page = (method, params = {}) =>
    new Promise((resolve) => {
      waiting.set(++last, resolve);
      socket.send(JSON.stringify({ id: last, method, params }));
    });
  if (first) await click("Abrir o Coolhead");
  await click("Otimizações");
  if (!(await until(() => run(`!!document.querySelector(".choices li")`), 60))) throw Error("a lista não apareceu");
}
const run = async (expression) =>
  (await page("Runtime.evaluate", { expression, returnByValue: true })).result?.value;
async function click(text) {
  const found = await until(
    () =>
      run(`(() => {
        const button = [...document.querySelectorAll("button")]
          .findLast((item) => item.textContent.trim().startsWith(${JSON.stringify(text)}) && !item.disabled);
        button?.click();
        return !!button;
      })()`),
    30,
  );
  if (!found) throw Error(`não achei o botão ${text}`);
  await sleep(500);
}
const text = () => run("document.body.innerText");
const shows = (what, seconds = 30) => until(async () => (await text()).includes(what), seconds);
async function picture(name) {
  const { data } = await page("Page.captureScreenshot", { format: "png" });
  writeFileSync(`${out}/${name}.png`, Buffer.from(data, "base64"));
}
const undoable = () => run(`document.querySelectorAll(".choices .undo:enabled").length`);
const choose = () =>
  run(`(() => { const all = document.querySelectorAll(".choices input"); all.forEach((item) => item.click()); return all.length; })()`);
const kill = () => execFileSync("taskkill", ["/f", "/im", "Coolhead.exe"]);

async function main() {
  // Abre a porta de teste da parte visual. O WebView2 ignora a variável de ambiente em programa de administrador.
  powershell(`
    $key = 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments'
    New-Item $key -Force | Out-Null
    Set-ItemProperty $key Coolhead.exe '--remote-debugging-port=${PORT}'`);
  // Num Windows novo a gravação já vem desligada: liga para ter o que mudar.
  powershell(`
    $key = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR'
    if (-not (Test-Path $key)) { New-Item $key -Force | Out-Null }
    Set-ItemProperty $key HistoricalCaptureEnabled 1 -Type DWord`);
  const before = settings();
  check("antes", true, JSON.stringify(before));

  await open(true);
  const chosen = await choose();
  await sleep(300);
  await picture("1-lista");
  check("os quatro ajustes na lista", chosen === 4, `${chosen}`);
  check("a placa de vídeo fica de fora", !(await text()).includes("Placa de vídeo"));
  await click("Aplicar");
  same("escolher não muda nada", before);
  await picture("2-confirma");
  await click("Criar ponto e aplicar");
  check("proteção desligada: pergunta", await shows("Nada foi mudado ainda", 120));
  await picture("3-protecao");
  same("proteção desligada: nada mudou", before);
  check("proteção desligada: nenhum ponto", points() === 0);

  await click("Ligar proteção e tentar de novo");
  check("aplica os quatro", await until(async () => (await undoable()) === 4, 180), `${await undoable()}`);
  await picture("4-aplicado");
  const after = { jogo: 1, gravacao: 0, mouse: "0 0 0", janela: `${before.janela ?? ""}SwapEffectUpgradeEnable=1;` };
  same("o Windows guardou os quatro", after);
  check("ponto de restauração na lista do Windows", points() === 1);

  powershell("Set-ItemProperty HKCU:\\Software\\Microsoft\\GameBar AutoGameModeEnabled 0 -Type DWord");
  await click("O que mudou");
  await click("Desfazer tudo");
  check("outro programa mudou: pergunta", await shows("Outro programa mudou isto depois"));
  await picture("5-outro-programa");
  same("antes da resposta, nada volta", { ...after, jogo: 0 });
  await click("Voltar mesmo assim");
  check("desfaz tudo", await shows("Nenhum ajuste ligado pelo Coolhead", 60));
  await picture("6-desfeito");
  same("tudo como antes", before);

  // Queda no meio: o registro diz "ia mudar", o valor já mudou e o app morreu.
  await click("Voltar aos ajustes");
  await choose();
  await sleep(300);
  await click("Aplicar");
  await click("Criar ponto e aplicar");
  check("aplica de novo no mesmo dia", await until(async () => (await undoable()) === 4, 180));
  check("segundo ponto criado", points() === 2);
  same("valores aplicados de novo", after);
  kill();
  const record = readFileSync(RECORD, "utf8");
  writeFileSync(RECORD, record.replace(/"on"/g, '"pending"'));
  await sleep(3000);
  await open();
  check("avisa que resolveu a queda", await shows("ficou pela metade"));
  await picture("7-recuperado");
  same("depois da queda, tudo como antes", before);
}

try {
  await main();
} catch (error) {
  check("roteiro", false, `${error}`);
  console.log(powershell("Get-CimInstance Win32_Process -Filter \"Name='Coolhead.exe' or Name='msedgewebview2.exe'\" | ForEach-Object CommandLine"));
  if (page) await Promise.race([picture("erro"), sleep(5000)]);
}
try {
  kill();
} catch {
  // Já estava fechado.
}
process.exit(bad ? 1 : 0);
