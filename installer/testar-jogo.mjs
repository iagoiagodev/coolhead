// Modo Jogo e Testar FPS no jogo de verdade, com programas nossos no papel de jogo e de programa de fundo.
// SÓ para máquina descartável: muda o plano de energia, fecha programas e desinstala.
// node testar-jogo.mjs <pasta do app> <pasta do resultado> <alvo.exe> modo|comparar|ajuste
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { icon, screen } from "./janela.mjs";
import { call, check, click, finish, front, kill, open, picture, powershell, prepare, run, shows, sleep, text, uninstall, until } from "./tela.mjs";

const [, , app, out, target, part] = process.argv;
const ALVO = resolve(target);
const FOLDER = `${process.env.USERPROFILE}\\prova-jogo`;
const HIGH = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
const BALANCED = "381b4222-f694-41f0-9685-ff5bb260df2e";
prepare(app, out, `${part}.txt`);
mkdirSync(FOLDER, { recursive: true });

/** Um programa com janela. O teimoso não fecha, como quem tem algo sem salvar. */
const windowed = (name, title, stubborn) =>
  powershell(`
    Add-Type -OutputType WindowsApplication -ReferencedAssemblies System.Windows.Forms -OutputAssembly '${FOLDER}\\${name}.exe' -TypeDefinition @'
      [assembly: System.Reflection.AssemblyTitle("${title}")]
      static class Program {
        [System.STAThread] static void Main() {
          string self = System.Reflection.Assembly.GetExecutingAssembly().Location;
          System.IO.File.AppendAllText(self + ".txt", "abriu\\n");
          var window = new System.Windows.Forms.Form { Text = "${title}" };
          window.FormClosing += (sender, args) => { args.Cancel = ${stubborn}; };
          System.Windows.Forms.Application.Run(window);
        }
      }
'@`);
const times = (name) => {
  const file = `${FOLDER}\\${name}.exe.txt`;
  return existsSync(file) ? readFileSync(file, "utf8").trim().split("\n").length : 0;
};
/** Abre como numa conta comum: na máquina de teste, tudo é administrador. */
const limited = (exe, args = "") => execFileSync("runas.exe", ["/machine:amd64", "/trustlevel:0x20000", `"${exe}" ${args}`.trim()]);

const running = (name) => powershell(`@(Get-Process ${name} -ErrorAction Ignore).Count`) !== "0";
const plan = () => powershell("powercfg /getactivescheme").match(/[0-9a-f]{8}-[0-9a-f-]{27}/i)?.[0].toLowerCase();
const priority = () => powershell(`"$((Get-Process alvo -ErrorAction Ignore).PriorityClass)"`);
const state = () => `${plan()} ${priority()} comum=${running("comum")} teimoso=${running("teimoso")}`;
const info = () => call("game_mode_info");
const ready = () => until(async () => {
  const { active, working } = await info();
  return active?.ready && !working && active;
}, 40);
const idle = () => until(async () => {
  const { active, working } = await info();
  return !active && !working;
}, 40);

/** O Coolhead só reconhece o jogo que já esteve na frente. */
function play(asAdmin) {
  if (asAdmin) {
    const game = spawn(ALVO, ["1500", "--na-frente"], { stdio: ["ignore", "ignore", "pipe"] });
    game.stderr.on("data", (data) => console.log(`${data}`));
    game.on("exit", (code) => console.log(`o jogo saiu com ${code}`));
  } else limited(ALVO, "1500 --na-frente");
  if (!front()) {
    check("o jogo abre na frente", false);
    powershell(`
      Add-Type -AssemblyName System.Windows.Forms, System.Drawing
      $size = [Windows.Forms.SystemInformation]::VirtualScreen
      $image = [Drawing.Bitmap]::new($size.Width, $size.Height)
      try { [Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size); $image.Save('${resolve(out)}\\tela-inteira.png') } catch { "$_" }`);
  }
}
const quit = () => powershell("Get-Process alvo -ErrorAction Ignore | Stop-Process -Force; exit 0");
const toggle = (label) =>
  run(`(() => {
    const row = [...document.querySelectorAll(".mode label")].find((item) => item.textContent.includes(${JSON.stringify(label)}));
    const button = row?.querySelector("[role=switch]");
    button?.click();
    return !!button;
  })()`);

let before;
/** Aberto pelo teste, o jogo começa abaixo do normal: vale o que ele tinha, não o "Normal". */
let usual;
/** Ligou tudo: visto por fora do Coolhead. */
async function isOn(what) {
  const active = await ready();
  const ok = active && plan() === HIGH && priority() === "High" && !running("comum") && running("teimoso");
  check(what, ok, `${state()} ${JSON.stringify(active)}`);
}
async function isOff(what, opened) {
  await idle();
  const back = await until(() => running("comum") && times("comum") === opened, 20);
  check(what, back && plan() === before && [usual, ""].includes(priority()) && running("teimoso"), `${state()} abriu ${times("comum")}`);
}

/** Passa pela tela uma vez, como uma pessoa. */
async function setUp() {
  // O app desta parte abre sem administrador: o serviço que mede o FPS já tem de estar ligado.
  check("liga o serviço", spawnSync(`${app}\\coolhead-sensores.exe`, ["ligar"]).status === 0);
  windowed("comum", "Prova comum", false);
  windowed("teimoso", "Prova teimosa", true);
  // A máquina de teste já vem no alto desempenho. Um PC comum vem no equilibrado.
  powershell(`powercfg /setactive ${BALANCED}`);
  // No Windows 11 uma conta comum troca o plano (a parte "ajuste" confere). No Server, não: aqui fica igual ao 11.
  console.log(powershell(`
    powercfg /getsecuritydescriptor ActionSetActive
    powercfg /setsecuritydescriptor ActionSetActive 'O:BAG:SYD:P(A;CI;KRKW;;;BU)(A;CI;KA;;;BA)(A;CI;KA;;;SY)(A;CI;KA;;;CO)'
    powercfg /getsecuritydescriptor ActionSetActive`));
  before = plan();
  check("o plano de antes não é o de alto desempenho", before && before !== HIGH, before);
  limited(`${FOLDER}\\comum.exe`);
  limited(`${FOLDER}\\teimoso.exe`);
  await open(true, true);
  await call("set_panel_game", { path: ALVO, name: "Alvo", on: false });
  await click("Otimizações");
  await click("Modo Jogo");
  await shows("Em quais jogos");
  await click("Adicionar");
  await shows("Prova comum");
  const offered = await run(`[...document.querySelectorAll(".pick b")].map((item) => item.textContent).join(", ")`);
  check("oferece os nossos e nada do Windows", /Prova comum/.test(offered) && /Prova teimosa/.test(offered) && !/Explor|Coolhead/i.test(offered), offered);
  await run(`document.querySelectorAll(".pick label").forEach((item) => /Prova/.test(item.textContent) && item.querySelector("input").click())`);
  await picture("1-adicionar");
  await run(`[...document.querySelectorAll("dialog button, [role=dialog] button")].find((item) => item.textContent.trim() === "Adicionar").click()`);
  check("os dois entram na lista", await until(async () => (await info()).programs.length === 2, 15), JSON.stringify((await info()).programs));
  check("começa desligado", !(await info()).on);
}

async function mode() {
  await setUp();
  play();
  check("o jogo aparece na lista", await until(async () => /Alvo/.test(await run(`document.querySelector(".games-on").innerText`)), 30));
  await sleep(3000);
  usual = priority();
  check("desligado, nada muda", plan() === before && usual !== "High" && running("comum"), state());
  await toggle("Alvo");
  await toggle("Modo Jogo");
  check("ligar pede confirmação", (await shows("Ligar o Modo Jogo?")) && !(await info()).on);
  await picture("2-confirma");
  await click("Ligar");
  await isOn("liga com o jogo aberto");
  check("a tela conta o que fez", (await shows("1 programa fechado")) && (await text()).includes("Prova teimosa não fechou"));
  await picture("3-ligado");
  quit();
  await isOff("o jogo fechou: tudo volta", 2);

  play();
  await isOn("liga sozinho quando o jogo abre");
  await click("Desfazer agora");
  await isOff("Desfazer agora: tudo volta com o jogo aberto", 3);
  await sleep(4000);
  check("e não liga de novo neste jogo", !(await info()).active && priority() === usual, state());
  quit();
  await until(async () => !(await info()).active, 10);
  await sleep(3000);

  play();
  await isOn("liga na próxima vez");
  kill();
  quit();
  check("queda no meio: o plano ficou", plan() === HIGH && !running("comum"), state());
  await open(false, true);
  await isOff("ao abrir de novo, desfaz sozinho", 4);
  await click("Otimizações");
  await click("Modo Jogo");
  check("e conta isso", await shows("O Coolhead já desfez"));
  await picture("4-recuperado");

  // Um jogo de administrador recusa a mudança, como um anti-cheat faria.
  play(true);
  const refused = await ready();
  check("prioridade recusada: avisa e não insiste", refused?.priority === "refused" && refused.power === "on" && priority() !== "High", JSON.stringify(refused));
  check("a tela mostra a recusa", await shows("O jogo não deixou mudar"));
  await picture("5-recusa");
  quit();
  await isOff("depois da recusa, o resto volta", 5);

  play();
  await isOn("fechar o Coolhead: ligado antes");
  powershell("Get-Process Coolhead | ForEach-Object { [void]$_.CloseMainWindow() }");
  check("o Coolhead fecha", await until(() => !running("Coolhead"), 30));
  check("fechar o Coolhead desfaz tudo", plan() === before && priority() === usual && (await until(() => running("comum"), 10)), state());
  await open(false, true);
  // O Coolhead só reconhece o jogo que está na frente, e ele abriu na frente do jogo.
  check("o jogo volta para a frente", front());
  await isOn("ligado antes de desinstalar");
  uninstall();
  check("desinstalar devolve o plano de energia", await until(() => plan() === before, 60), state());
}

/** Uma gravação de 1 minuto no lado que falta. */
async function record(number, matches, look) {
  const side = await until(async () => {
    const { next, now } = await call("comparison_info");
    return next === now ? { next } : null;
  }, 60);
  check(`teste ${number}: o PC está no lado certo`, side && side.next === number > 3 && (await matches(number > 3)), `${JSON.stringify(side)} ${state()} ${JSON.stringify((await info()).active)}`);
  check("o jogo está na frente", front());
  await until(async () => (await call("sessions_info")).now.game?.fps, 30);
  await call("start_recording", { limitS: null });
  if (number === 1) {
    check("a tela mostra a gravação", await shows("Continue jogando", 20));
    await picture("6-gravando");
  }
  let last;
  const counted = await until(async () => {
    const seen = await look?.();
    if (seen !== last) console.log(`${new Date().toISOString()} ${seen}`);
    last = seen;
    const { open: test, done, note } = await call("comparison_info");
    if (note) return { note };
    if (!test) return { all: done[0].without.length + done[0].with.length };
    return test.without.length + test.with.length === number && { all: number };
  }, 100);
  check(`teste ${number} contou`, counted?.all === number, JSON.stringify(counted ?? (await call("sessions_info")).now));
}
async function result() {
  check("abre o resultado", await shows("Testar de novo", 20));
  const page = await text();
  check("com a regra na tela", page.includes("3 testes de cada lado") && /Sem diferença|Subiu de|Caiu de/.test(page));
  await sleep(1500);
  await picture("8-resultado");
  console.log(JSON.stringify((await call("comparison_info")).done));
}

async function compareMode() {
  await setUp();
  play();
  await until(async () => (await info()).games.some(({ name }) => name === "Alvo"), 30);
  usual = priority();
  await click("Testar FPS no jogo");
  check("explica antes de começar", await shows("mede o FPS em 6 gravações de 1 minuto"));
  await click("Começar");
  check("começa pelo lado sem", await shows("Teste 1 de 6"));
  for (const number of [1, 2, 3, 4, 5, 6]) {
    await record(number, (on) => (on ? plan() === HIGH && priority() === "High" : plan() === before && priority() === usual));
    if (number === 3) await picture("7-metade");
  }
  await result();
  await isOff("no fim, volta à escolha da pessoa: desligado", 2);
  check("o aviso depois do jogo vem ligado", (await call("game_alert")) === true);
  quit();
  check("o jogo fechou: a partida entra na lista", await until(async () => (await call("sessions_info")).rows.some(({ recorded }) => !recorded), 20));
  await sleep(1500);
  screen("9-aviso-do-jogo");
  // O recado do Windows quando a pessoa clica no aviso. Só leva a Jogos se o último aviso foi o da partida.
  icon(0x405);
  const here = () => run(`document.querySelector("nav [aria-current=page]")?.getAttribute("aria-label")`);
  check("o clique no aviso abre Jogos", await until(async () => (await here()) === "Jogos", 10), await here());
  check("com o resumo da partida", await shows("Última sessão", 10));
  await picture("10-resumo");
}

async function compareTweak() {
  // Sem mexer em permissão nenhuma: uma conta comum do Windows 11 troca o plano de energia.
  const plans = [];
  for (const wanted of [BALANCED, HIGH, BALANCED]) {
    execFileSync("runas.exe", ["/trustlevel:0x20000", `powercfg /setactive ${wanted}`]);
    plans.push(await until(() => plan() === wanted, 10));
  }
  check("no Windows 11, conta comum troca o plano", plans.every(Boolean), `${plans} ${powershell("powercfg /getsecuritydescriptor ActionSetActive")}`);
  const key = "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR";
  const value = () => powershell(`(Get-ItemProperty '${key}').HistoricalCaptureEnabled`);
  powershell(`
    if (-not (Test-Path '${key}')) { New-Item '${key}' -Force | Out-Null }
    Set-ItemProperty '${key}' HistoricalCaptureEnabled 1 -Type DWord`);
  await open(true);
  await call("set_panel_game", { path: ALVO, name: "Alvo", on: false });
  play(true);
  await until(async () => (await info()).games.some(({ name }) => name === "Alvo"), 30);
  await click("Otimizações");
  await until(() => run(`(() => {
    const row = [...document.querySelectorAll(".choices label")].find((item) => /gravação em segundo plano/i.test(item.textContent));
    row?.querySelector("input").click();
    return !!row;
  })()`), 20);
  await click("Testar FPS no jogo");
  await click("Começar");
  check("começar não muda nada", (await shows("Teste 1 de 6")) && value() === "1");
  for (const number of [1, 2, 3, 4, 5, 6]) {
    if (number === 4) {
      check("no meio, pede para aplicar", await shows("Agora aplique o ajuste"));
      await picture("7-metade");
      await click("Aplicar");
      await click("Criar ponto e aplicar");
      if (await shows("Nada foi mudado ainda", 60)) await click("Ligar proteção e tentar de novo");
      check("aplicou", await until(() => value() === "0", 120), value());
    }
    await record(number, (on) => value() === (on ? "0" : "1"), async () => {
      const { items, entries } = await call("tweaks_info");
      const { now } = await call("comparison_info");
      const mine = [...items, ...entries].filter(({ tweak }) => tweak === "gravacao");
      return `registro=${value()} lado=${now} ${JSON.stringify(mine)}`;
    });
  }
  await result();
  await click("Desfazer ajuste");
  check("desfaz pelo resultado", await until(() => value() === "1", 30), value());
  quit();
}

await finish({ modo: mode, comparar: compareMode, ajuste: compareTweak }[part]);
