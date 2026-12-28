// O serviço dos sensores de verdade: FPS sem administrador, discos, arquivo trocado e desinstalação.
// SÓ para máquina descartável: para o serviço, estraga arquivos do app e desinstala.
// node testar-leitura.mjs <pasta do app> <pasta do resultado> <alvo.exe>
import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { call, check, click, finish, front, kill, open, picture, powershell, prepare, run, sleep, text, uninstall, until } from "./tela.mjs";

const [, , app, out, target] = process.argv;
const ALVO = resolve(target);
const SERVICE = `${process.env.ProgramFiles}\\Coolhead`;
prepare(app, out, "leitura.txt");

const command = () => powershell(`(Get-CimInstance Win32_Service -Filter "Name='CoolheadSensores'").PathName`);
const status = () => powershell(`"$((Get-Service CoolheadSensores -ErrorAction Ignore).Status)"`);
/** Quem abriu cada PresentMon que está rodando. */
const parents = () =>
  powershell(`
    Get-CimInstance Win32_Process -Filter "Name like 'PresentMon%'" |
      ForEach-Object { (Get-CimInstance Win32_Process -Filter "ProcessId=$($_.ParentProcessId)").Name }`)
    .split(/\r?\n/)
    .filter(Boolean);
/** As sessões de eventos do Windows que o PresentMon abre: a do serviço e a do app. */
const names = () => powershell("logman query -ets | Select-String 'coolhead-servico|pcmon'; exit 0").replace(/\s+/g, " ");
const sessions = () => powershell(`(logman query -ets | Select-String 'coolhead-servico|pcmon').Count`);
const stopped = (seconds = 20) => until(() => !parents().length && sessions() === "0", seconds);

/** Os quadros que o próprio programa de teste contou, um número por segundo. */
const drawn = [];
let drawing;
function draw() {
  drawing = spawn(ALVO, ["900", "--na-frente"], { env: { ...process.env, COOLHEAD_LIVRE: "1" } });
  drawing.on("error", (error) => check("programa de teste", false, `${error}`));
  drawing.stderr.on("data", (data) => appendFileSync(`${out}/alvo-erros.txt`, data));
  drawing.stdout.on("data", (data) => {
    for (const [, fps] of `${data}`.matchAll(/fps=([\d.]+)/g)) drawn.push({ at: Date.now(), fps: Number(fps) });
  });
}
/** Abre o Coolhead como numa conta comum, com o programa de teste na frente. */
async function start(first) {
  await open(first, true);
  await listen();
  if (!drawing) draw();
  await sleep(1500);
  check("programa de teste na frente", front());
}
/** O que o PresentMon vê sem o Coolhead no meio, para entender uma falha. */
const alone = () =>
  spawnSync(
    `${app}\\presentmon\\PresentMon-2.6.1-x64.exe`,
    ["--session_name", "teste", "--output_stdout", "--no_console_stats", "--timed", "3", "--terminate_after_timed", "--no_track_display", "--no_track_gpu", "--no_track_input"],
    { encoding: "utf8", timeout: 20_000 },
  );

const mean = (list) => list.reduce((sum, value) => sum + value, 0) / list.length;
const between = (from, to) => mean(drawn.filter(({ at }) => at >= from && at <= to).map(({ fps }) => fps));
const close = (a, b, limit = 0.05) => Math.abs(a - b) <= b * limit;

/** Guarda cada leitura que o app manda para a própria tela. */
const listen = () =>
  run(`(() => {
    window.__leituras = [];
    const tauri = window.__TAURI_INTERNALS__;
    const handler = tauri.transformCallback(({ payload }) => window.__leituras.push({ at: Date.now(), ...payload }));
    return tauri.invoke("plugin:event|listen", { event: "snapshot", target: { kind: "Any" }, handler }).then(() => true);
  })()`);
const readings = async () => JSON.parse(await run("JSON.stringify(window.__leituras)"));
const latest = async () => JSON.parse(await run("JSON.stringify(window.__leituras.at(-1) ?? null)"));
const measured = async () => {
  const now = await latest();
  return now && Date.now() - now.at < 3000 && now.fps?.app.toLowerCase() === "alvo.exe" ? now : null;
};

async function fps() {
  check("sem app aberto, PresentMon parado", !parents().length && sessions() === "0", names());
  await start(false);
  const works = await until(measured, 40);
  // Aqui o Windows desenha pelo processador: com placa de vídeo o PresentMon segue o quadro até a tela.
  check("FPS sem administrador", works, JSON.stringify((await latest())?.fps_state));
  if (!works) {
    const { stdout, stderr } = alone();
    appendFileSync(`${out}/presentmon.txt`, `${stderr}\n${stdout.split("\n").slice(0, 300).join("\n")}`);
  }
  check("quem abre o PresentMon é o serviço", `${parents()}` === "coolhead-sensores.exe", `${parents()}`);

  await sleep(3000);
  const from = Date.now();
  await sleep(15_000);
  const seen = (await readings()).filter(({ at, fps }) => at >= from && fps).map((item) => item.fps.fps);
  const [known, shown] = [between(from, Date.now()), mean(seen)];
  check("FPS igual ao do programa", seen.length > 10 && close(shown, known), `leu ${shown.toFixed(1)}, desenhou ${known.toFixed(1)}`);

  await click("Avançado");
  await sleep(1500);
  const line = (await text()).match(/\nFPS\s+(\d+)/)?.[1];
  check("FPS na tela", close(Number(line), known, 0.15), `${line}`);
  await picture("1-avancado");
}

async function recording() {
  // Só entra na lista de jogos: desligado, o Coolhead não entra no programa.
  await call("set_panel_game", { path: ALVO, name: "Alvo", on: false });
  const game = await until(async () => (await call("sessions_info")).now.game, 20);
  check("Jogos reconhece o programa", game?.name === "Alvo", JSON.stringify(game));
  const from = Date.now();
  await call("start_recording", { limitS: 12 });
  const row = await until(async () => (await call("sessions_info")).rows.find((item) => item.recorded), 40);
  const known = between(from, from + 12_000);
  check("gravação com o FPS certo", row && close(row.average_fps, known), `gravou ${row?.average_fps?.toFixed(1)}, desenhou ${known.toFixed(1)}`);
  await click("Jogos");
  await picture("2-jogos");
}

async function overlay() {
  const window = (await call("open_windows")).find(({ name, title }) => /alvo|teste do painel/i.test(`${name} ${title}`));
  check("janela na lista", window, window?.title);
  if (!window) return;
  await call("pick_window", { id: window.id });
  // Antes dos primeiros quadros ele mostra um traço.
  const shown = await until(async () => Number.parseFloat((await call("floating"))?.view.fps), 20);
  check("FPS no overlay por cima da janela", close(shown, drawn.at(-1).fps, 0.2), `${shown}`);
  await sleep(1500);
  powershell(`
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object Drawing.Bitmap $area.Width, $area.Height
    [Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $image.Save("${resolve(out)}\\3-overlay.png")`);
  await call("pick_window", { id: null });
}

async function board() {
  // A máquina virtual não tem chip de sensores: tem de dizer o motivo, sem número nenhum.
  const { board, cpu } = await latest();
  const numbers = [...board.temperatures, ...board.fans, ...board.voltages];
  check("placa-mãe: motivo, sem número inventado", board.state !== "ready" && !numbers.length, JSON.stringify(board));
  check("placa-mãe: o serviço respondeu", board.state !== "needs_service", `processador: ${JSON.stringify({ ...cpu, threads: undefined })}`);
}

async function disks() {
  const { disks } = await latest();
  // Um disco virtual pode não informar nada: o que não pode é virar zero.
  const honest = disks.every(({ health }) => health && health.temperature_c !== 0 && (health.state === "ready" || health.temperature_c == null));
  check("discos: leitura ou motivo, nunca zero", disks.length && honest, JSON.stringify(disks.map(({ name, health }) => ({ name, ...health }))));
  check("discos: o serviço respondeu", disks.every(({ health }) => health && health.state !== "needs_service"));
}

async function endings() {
  powershell("Stop-Service CoolheadSensores");
  check("serviço parado encerra o PresentMon", await stopped());
  check("sem serviço, sem FPS e com o motivo", await until(async () => {
    const now = await latest();
    return !now.fps && now.fps_state !== "ready" && now.fps_state;
  }, 20), JSON.stringify((await latest()).fps_state));
  powershell("Start-Service CoolheadSensores");
  check("serviço de volta, FPS de volta", await until(measured, 40));

  powershell("Get-Process Coolhead | ForEach-Object { [void]$_.CloseMainWindow() }");
  check("fechar o app encerra o PresentMon", await stopped());
  await start(false);
  check("reabrir volta a medir", await until(measured, 40));
  kill();
  check("queda do app encerra o PresentMon", await stopped());
  await start(false);
  check("depois da queda volta a medir", await until(measured, 40));

  // Matar o serviço é a queda dele: o Windows encerra o PresentMon e liga o serviço de novo.
  powershell("Stop-Process -Name coolhead-sensores -Force");
  check("queda do serviço encerra o PresentMon", await until(() => !parents().length, 10));
  check("o Windows religa o serviço e o FPS volta", (await until(() => status() === "Running", 30)) && (await until(measured, 40)));
}

/** Muda um byte do arquivo durante `test` e depois devolve o original. */
async function tampered(file, test) {
  copyFileSync(file, `${out}/original.bin`);
  const bytes = readFileSync(file);
  bytes[bytes.length - 1] ^= 1;
  writeFileSync(file, bytes);
  await test();
  copyFileSync(`${out}/original.bin`, file);
}

async function refusals() {
  await tampered(`${app}\\coolhead-sensores.exe`, async () => {
    const answer = await call("turn_on_service");
    check("serviço trocado: o app recusa", `${answer}`.includes("não é o original"), `${answer}`);
  });
  await tampered(`${app}\\presentmon\\PresentMon-2.6.1-x64.exe`, () => {
    const { status: code } = spawnSync(`${app}\\coolhead-sensores.exe`, ["ligar"]);
    check("PresentMon trocado: o serviço recusa", code === 1, `código ${code}`);
  });
  check("depois das recusas, o serviço continua", status() === "Running" && command().endsWith("servico 3"));
  check("e o FPS também", await until(measured, 40));
  const { status: code } = spawnSync(`${app}\\coolhead-sensores.exe`, ["ligar"]);
  check("ligar de novo com os arquivos certos", code === 0 && status() === "Running", `código ${code}`);
}

async function leaving() {
  kill();
  drawing.kill();
  await sleep(2000);
  const mcp = `${app}\\coolhead-mcp.exe`;
  const claude = `${process.env.APPDATA}\\Claude\\claude_desktop_config.json`;
  const codex = `${process.env.USERPROFILE}\\.codex\\config.toml`;
  const other = { command: "outro.exe", args: ["a"] };
  mkdirSync(resolve(claude, ".."), { recursive: true });
  mkdirSync(resolve(codex, ".."), { recursive: true });
  writeFileSync(claude, JSON.stringify({ tema: "escuro", mcpServers: { outro: other, coolhead: { command: mcp } } }, null, 2));
  const kept = `# minha nota\nmodel = "exemplo"\n\n[mcp_servers.outro]\ncommand = "outro.exe"\n`;
  writeFileSync(codex, `${kept}\n[mcp_servers.coolhead]\ncommand = '${mcp}'\n`);

  check("desinstala", uninstall() === "0");
  const left = JSON.parse(readFileSync(claude, "utf8"));
  check("Claude: só a parte do Coolhead saiu", JSON.stringify(left) === JSON.stringify({ tema: "escuro", mcpServers: { outro: other } }), JSON.stringify(left));
  const codexLeft = readFileSync(codex, "utf8");
  check("Codex: só a parte do Coolhead saiu", codexLeft.trim() === kept.trim(), JSON.stringify(codexLeft));
  check("sem serviço sobrando", await until(() => status() === "", 60));
  check("sem PresentMon nem pasta do serviço", await until(() => !existsSync(`${SERVICE}\\PresentMon-2.6.1-x64.exe`) && !existsSync(`${SERVICE}\\coolhead-sensores.exe`), 30));
  check("sem a escolha do instalador sobrando", powershell("Test-Path HKCU:\\Software\\Coolhead") === "False");
  check("sem sessão de eventos sobrando", sessions() === "0");
}

await finish(async () => {
  check("antes da primeira abertura, sem serviço", status() === "");
  await open(true);
  check("aberto como administrador, liga o serviço sozinho", await until(() => status() === "Running", 90), status());
  await until(async () => (await call("service_state")) === "current", 60);
  // Numa queda, o Windows só guarda a sessão de eventos: a abertura seguinte a aproveita e fecha direito.
  kill();
  check("queda do app administrador encerra o PresentMon", await until(() => !parents().length, 20), names());
  await open(false);
  await until(() => parents().includes("Coolhead.exe"), 40);
  powershell("Get-Process Coolhead | ForEach-Object { [void]$_.CloseMainWindow() }");
  check("fechar o app administrador encerra o PresentMon e a sessão", await stopped(), names());
  check("serviço na versão nova", status() === "Running" && command().endsWith("servico 3"), command());
  check("PresentMon na pasta do serviço", existsSync(`${SERVICE}\\PresentMon-2.6.1-x64.exe`));
  await fps();
  await recording();
  await overlay();
  await disks();
  await board();
  await endings();
  await refusals();
  await leaving();
});
