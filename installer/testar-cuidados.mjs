// Usa a Inicialização e a Limpeza do Coolhead instalado e confere no Windows o que mudou.
// SÓ para máquina descartável com Windows 11: muda o que abre com o Windows e apaga arquivos temporários.
// node testar-cuidados.mjs <pasta do app> <pasta do resultado>
import { existsSync, mkdirSync, openSync, readFileSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { check, click, finish, open, picture, powershell, prepare, program, run, shows, sleep, text, until } from "./tela.mjs";

const [, , app, out] = process.argv;
const LOCAL = process.env.LOCALAPPDATA;
const TEMP = `${LOCAL}\\Temp`;
// Fora das pastas que o Coolhead limpa.
const OUTSIDE = `${process.env.USERPROFILE}\\prova`;
const DOWNLOADS = `${process.env.USERPROFILE}\\Downloads`;
prepare(app, out, "cuidados.txt");

const RUN = "HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/** O começo do valor que liga e desliga cada um, lido sem passar pelo Coolhead. */
const switches = () =>
  powershell(`
    $base = 'Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved'
    function Get-First($Key, $Name, $Root = 'HKCU:') {
      $value = (Get-ItemProperty "$Root\\$base\\$Key" -ErrorAction Ignore).$Name
      if ($null -eq $value) { 'nada' } else { $value[0] }
    }
    "$(Get-First Run 'prova-ligado') $(Get-First Run 'prova-desligado') $(Get-First StartupFolder 'prova-pasta.lnk') $(Get-First Run 'prova-todos' 'HKLM:')"`);
const names = ["ligado", "desligado", "pasta", "todos"];
const times = (name) => {
  const file = `${OUTSIDE}\\${name}.exe.txt`;
  return existsSync(file) ? readFileSync(file, "utf8").trim().split("\n").length : 0;
};
/** Faz o Windows abrir de novo o que abre com ele, como ao entrar na conta. */
function enter() {
  powershell(`
    # O Windows 11 espera o PC ficar parado antes de abrir os programas, e aqui ele nunca fica.
    $wait = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Serialize'
    New-Item $wait -Force | Out-Null
    Set-ItemProperty $wait StartupDelayInMSec 0 -Type DWord
    Set-ItemProperty $wait WaitForIdleState 0 -Type DWord
    Get-Process ligado, desligado, pasta, todos -ErrorAction Ignore | Stop-Process -Force
    # As marcas de "já abri nesta sessão" saem antes, porque o Explorer volta sozinho.
    Get-ChildItem HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo -ErrorAction Ignore | ForEach-Object {
      foreach ($mark in 'RunStuffHasBeenRun', 'StartupHasBeenRun', 'UserInitHasBeenRun') { Remove-Item "$($_.PSPath)\\$mark" -Recurse -ErrorAction Ignore }
    }
    Stop-Process -Name explorer -Force -ErrorAction Ignore
    Start-Sleep 3
    if (-not (Get-Process explorer -ErrorAction Ignore)) { Start-Process explorer }
    exit 0`);
}
/** Para entender uma falha: quem é o shell e o que ele já marcou como aberto. */
const shell = () =>
  powershell(`
    "sessão $((Get-Process -Id $PID).SessionId), usuário $env:USERNAME, " + (@(Get-CimInstance Win32_Process -Filter "Name='explorer.exe' or Name='winlogon.exe' or Name='sihost.exe'" |
      ForEach-Object { "$($_.Name) na sessão $($_.SessionId) [$($_.CommandLine)]" }) -join ', ')
    "shell: " + (Get-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon').Shell
    Get-ChildItem HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo -Recurse -ErrorAction Ignore | ForEach-Object { $_.Name }
    exit 0`);
const toggle = (name) =>
  run(`(() => {
    const row = [...document.querySelectorAll(".upkeep li")].find((item) => item.querySelector("b").textContent === ${JSON.stringify(name)});
    const button = row?.querySelector("[role=switch]");
    button?.click();
    return !!button;
  })()`);
const isSwitched = async (what, expected) =>
  check(what, await until(() => switches() === expected, 20), switches());

async function startup() {
  mkdirSync(OUTSIDE, { recursive: true });
  for (const name of names) program(`${OUTSIDE}\\${name}.exe`, `Prova ${name}`);
  powershell(`
    if (-not (Test-Path '${RUN}')) { New-Item '${RUN}' -Force | Out-Null }
    Set-ItemProperty '${RUN}' 'prova-ligado' '"${OUTSIDE}\\ligado.exe" --oculto'
    Set-ItemProperty '${RUN}' 'prova-desligado' '${OUTSIDE}\\desligado.exe'
    Set-ItemProperty HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run 'prova-todos' '"${OUTSIDE}\\todos.exe"'
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$([Environment]::GetFolderPath('Startup'))\\prova-pasta.lnk")
    $link.TargetPath = '${OUTSIDE}\\pasta.exe'
    $link.Save()`);
  enter();
  const opened = await until(() => names.every((name) => times(name) === 1), 90);
  // Nesta máquina o Windows pode não abrir nada, nem antes do Coolhead: aí não há o que comparar.
  if (opened) check("sem o Coolhead, o Windows abre os quatro", true);
  else console.log(`NÃO PROVADO: esta máquina não abre os programas da inicialização. ${names.map(times).join(" ")}\n${shell()}`);

  await open(true);
  await click("Otimizações");
  await click("Inicialização");
  check("os nossos na lista", (await shows("Prova desligado", 60)) && (await text()).includes("prova-pasta"));
  await picture("1-inicializacao");
  await isSwitched("abrir a tela não muda nada", "nada nada nada nada");
  await toggle("Prova desligado");
  await isSwitched("desliga o do registro", "nada 3 nada nada");
  await until(() => run(`!document.querySelector(".upkeep [role=switch]:disabled")`), 20);
  await toggle("prova-pasta");
  await isSwitched("desliga o da pasta", "nada 3 3 nada");
  await until(() => run(`!document.querySelector(".upkeep [role=switch]:disabled")`), 20);
  await toggle("Prova todos");
  await click("Cancelar");
  await isSwitched("o de todas as contas pergunta antes", "nada 3 3 nada");
  await toggle("Prova todos");
  await sleep(300);
  await picture("2-todas-as-contas");
  await click("Desligar para todos");
  await isSwitched("desliga o de todas as contas", "nada 3 3 3");
  await picture("2-desligados");
  check("nada foi desinstalado", existsSync(`${OUTSIDE}\\desligado.exe`) && powershell(`(Get-ItemProperty '${RUN}').'prova-desligado'`) !== "");

  if (opened) {
    enter();
    const kept = await until(() => times("ligado") === 2, 90);
    await sleep(15000);
    check("desligados não abrem, o outro sim", kept && ["desligado", "pasta", "todos"].every((name) => times(name) === 1), names.map(times).join(" "));
  }

  await click("O que mudou");
  check("conta os três", await shows("3 programas mudados na inicialização"));
  await picture("3-mudou");
  await click("Desfazer tudo");
  check("desfaz os três", await shows("Nenhum ajuste ligado pelo Coolhead", 30));
  await isSwitched("o Windows voltou ao que era", "nada nada nada nada");
  if (opened) {
    enter();
    const back = await until(() => names.every((name) => times(name) >= 2) && times("ligado") === 3, 90);
    check("religados abrem de novo", back, names.map(times).join(" "));
  }
  powershell("Get-Process ligado, desligado, pasta, todos -ErrorAction Ignore | Stop-Process -Force; exit 0");
  await click("Voltar aos ajustes");
}

/** Cria um arquivo de 3 MB. */
const file = (path) => writeFileSync(path, Buffer.alloc(3 * 1024 ** 2, 1));
/** Põe as três datas dez dias atrás, na ordem recebida: a pasta depois do que está nela. */
const age = (...paths) =>
  powershell(`
    $old = (Get-Date).AddDays(-10)
    foreach ($path in ${paths.map((path) => `'${path}'`).join(", ")}) {
      $item = Get-Item -LiteralPath $path -Force
      $item.CreationTime = $old; $item.LastAccessTime = $old; $item.LastWriteTime = $old
    }`);

async function cleanup() {
  const at = (name) => `${TEMP}\\prova-${name}`;
  const dump = `${LOCAL}\\CrashDumps\\prova.dmp`;
  for (const folder of [at("pasta"), at("mista"), at("juncao"), `${OUTSIDE}\\alvo`, `${LOCAL}\\CrashDumps`, DOWNLOADS]) {
    mkdirSync(folder, { recursive: true });
  }
  const goes = [at("velho.tmp"), at("pasta"), dump];
  const stays = {
    "o arquivo novo": at("novo.tmp"),
    "o arquivo em uso": at("usado.tmp"),
    "o que mudou depois da lista": at("mudou.tmp"),
    "a pasta com algo novo": `${at("mista")}\\velho.bin`,
    "a pasta com junção": `${at("juncao")}\\velho.bin`,
    "a junção solta": at("solta"),
    "o alvo das junções": `${OUTSIDE}\\alvo\\meu.txt`,
    "o alvo do atalho": `${OUTSIDE}\\meu.txt`,
    "o arquivo em Downloads": `${DOWNLOADS}\\prova.txt`,
  };
  for (const path of [goes[0], `${goes[1]}\\dentro.bin`, dump, ...Object.values(stays).filter((path) => path !== at("solta"))]) file(path);
  file(`${at("mista")}\\novo.bin`);
  symlinkSync(`${OUTSIDE}\\alvo`, `${at("juncao")}\\fora`, "junction");
  symlinkSync(`${OUTSIDE}\\alvo`, at("solta"), "junction");
  symlinkSync(`${OUTSIDE}\\meu.txt`, at("atalho.tmp"), "file");
  age(goes[0], `${goes[1]}\\dentro.bin`, goes[1], dump, at("usado.tmp"), at("mudou.tmp"), stays["a pasta com algo novo"], at("mista"));
  age(stays["a pasta com junção"], at("juncao"), stays["o alvo das junções"], `${OUTSIDE}\\alvo`, stays["o alvo do atalho"], stays["o arquivo em Downloads"]);
  openSync(at("usado.tmp"), "r");

  await click("Limpeza");
  check("acha o que limpar", await until(() => run(`!!document.querySelector(".upkeep .button.main:enabled")`), 60));
  await picture("4-limpeza");
  await click("Limpar");
  const listed = await text();
  check("a lista mostra os nossos", goes.every((path) => listed.includes(path)));
  const wrong = [at("novo"), at("usado"), at("mista"), at("juncao"), at("solta"), at("atalho"), OUTSIDE, DOWNLOADS].filter(
    (path) => listed.includes(path),
  );
  check("a lista não mostra o que fica", !wrong.length, wrong.join(" "));
  await picture("5-confirma");
  await click("Cancelar");
  check("cancelar não apaga nada", goes.every((path) => existsSync(path)));

  utimesSync(at("mudou.tmp"), new Date(), new Date());
  await click("Limpar");
  await click("Apagar");
  check("conta o que limpou", await shows("Pronto:", 120), (await text()).match(/Pronto:.*/)?.[0]);
  await picture("6-limpo");
  check("apagou os três", goes.every((path) => !existsSync(path)), goes.filter((path) => existsSync(path)).join(" "));
  for (const [what, path] of Object.entries(stays)) check(`fica ${what}`, existsSync(path));
}

await finish(async () => {
  await startup();
  await cleanup();
});
