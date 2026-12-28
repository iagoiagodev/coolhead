// O pedido de administrador ao abrir: aceito, recusado, em conta comum e com o app já aberto.
// SÓ para máquina descartável: cria contas, muda o pedido do Windows, instala e desinstala.
// node testar-permissao.mjs <Coolhead-Setup.exe> <pasta do resultado>
//
// A conta da máquina de teste é o Administrador de fábrica, que nunca vê o pedido. A conta "pessoa" é como a de um
// PC comum: administradora, mas sem a permissão até dizer sim. O sim daqui é dado pelo Windows, sem ninguém clicar.
import { randomUUID } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { becomes, LEFT_CLICK, look, poke, taskbar, TYPES } from "./janela.mjs";
import { call, check, click, entered, finish, open, picture, powershell, prepare, run, shows, sleep, until } from "./tela.mjs";

const [, , setup, out] = process.argv;
const HERE = "C:\\prova";
process.env.PROVA_SENHA = `Aa1!${randomUUID()}`;
const appOf = (user) => `C:\\Users\\${user}\\AppData\\Local\\Coolhead\\current`;
const POLICY = "HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System";
prepare(appOf("pessoa"), out, "permissao.txt");
mkdirSync(HERE, { recursive: true });
copyFileSync(setup, `${HERE}\\setup.exe`);

/** Abre um programa numa das contas de teste. Com `wait`, devolve o código de saída. */
const as = (user, file, args = "", wait = 0, input = "") =>
  powershell(
    `
    $password = ConvertTo-SecureString $env:PROVA_SENHA -AsPlainText -Force
    $options = @{ FilePath = '${file}'; WorkingDirectory = '${HERE}'; LoadUserProfile = $true; PassThru = $true
      Credential = [pscredential]::new('.\\${user}', $password) }
    ${args ? `$options.ArgumentList = '${args}'` : ""}
    ${input ? `$options.RedirectStandardInput = '${input}'; $options.RedirectStandardOutput = '${input}.saida'` : ""}
    $process = Start-Process @options
    $null = $process.Handle
    if (${wait}) { if ($process.WaitForExit(${wait * 1000})) { $process.ExitCode } else { Stop-Process $process -Force; 'travou' } }`,
    !wait,
  );

/** Cada Coolhead aberto: a conta, se é administrador, se já mostra janela e o número dele. */
const opened = () =>
  JSON.parse(
    powershell(`
      Add-Type -Namespace Win -Name Token -MemberDefinition @'
        [DllImport("advapi32.dll")] public static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("advapi32.dll")] public static extern bool GetTokenInformation(IntPtr token, int kind, out int value, int size, out int used);
'@
      [Diagnostics.Process]::EnterDebugMode()
      $list = Get-Process Coolhead -IncludeUserName -ErrorAction Ignore | ForEach-Object {
        $token = [IntPtr]::Zero; $value = -1; $used = 0
        [void][Win.Token]::OpenProcessToken($_.Handle, 8, [ref]$token)
        [void][Win.Token]::GetTokenInformation($token, 20, [ref]$value, 4, [ref]$used)
        @{ user = $_.UserName.Split('\\')[-1]; admin = $value; window = [bool]($_.MainWindowHandle -ne 0); id = $_.Id }
      }
      ConvertTo-Json @($list) -Compress`) || "[]",
  );
const same = (list, user, admin) => list.length === 1 && list[0].user === user && list[0].admin === admin && list[0].window;
/** Um só, com janela, e continua assim depois de alguns segundos. */
async function only(what, user, admin) {
  await until(() => same(opened(), user, admin), 60);
  await sleep(5000);
  const list = opened();
  check(what, same(list, user, admin), JSON.stringify(list));
  return list[0]?.id;
}
const service = () => powershell(`"$((Get-Service CoolheadSensores -ErrorAction Ignore).Status)"`);
const prompts = () => Number(powershell("@(Get-Process consent -ErrorAction Ignore).Count"));
const policy = (name, value) => powershell(`Set-ItemProperty '${POLICY}' ${name} ${value}`);
/** `aceita` diz sim sozinho; `pergunta` mostra o pedido, que o teste recusa fechando. */
const admins = (answer) => policy("ConsentPromptBehaviorAdmin", answer === "aceita" ? 0 : 5);
async function close() {
  powershell("Get-Process Coolhead -ErrorAction Ignore | Stop-Process -Force; exit 0");
  await until(() => !opened().length, 20);
  await sleep(2000);
}
const launch = (user) => as(user, `${appOf(user)}\\Coolhead.exe`);
const install = (user, args = "") => as(user, `${HERE}\\setup.exe`, `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART ${args}`, 420);
/** O que o instalador guardou. Sem programa da conta aberto, o Windows tira o registro dela do ar. */
const choice = (user) =>
  powershell(`
    $id = (Get-LocalUser ${user}).SID.Value
    $loaded = Test-Path "Registry::HKEY_USERS\\$id\\Software"
    if (-not $loaded) { $id = 'prova'; reg load HKU\\prova C:\\Users\\${user}\\NTUSER.DAT | Out-Null; if ($LASTEXITCODE) { 'registro preso' } }
    if ((reg query "HKU\\$id\\Software\\Coolhead" /v Leitura) -join '' -match '0x(\\d)') { $Matches[1] }
    if (-not $loaded) { reg unload HKU\\prova | Out-Null }`);

function accounts() {
  powershell(`
    $password = ConvertTo-SecureString $env:PROVA_SENHA -AsPlainText -Force
    New-LocalUser pessoa -Password $password | Out-Null
    Add-LocalGroupMember -SID S-1-5-32-544 -Member pessoa
    New-LocalUser comum -Password $password | Out-Null
    Add-LocalGroupMember -SID S-1-5-32-545 -Member comum
    icacls '${HERE}' /grant '*S-1-1-0:(OI)(CI)F' | Out-Null
    Set-ItemProperty '${POLICY}' PromptOnSecureDesktop 0
    Set-ItemProperty '${POLICY}' ConsentPromptBehaviorUser 0`);
}

async function refused() {
  admins("pergunta");
  launch("pessoa");
  check("abrir sem administrador mostra o pedido do Windows", await until(() => prompts() === 1, 40));
  const before = opened();
  check("nenhuma janela antes da resposta", before.length === 1 && !before[0].window, JSON.stringify(before));
  launch("pessoa");
  await sleep(5000);
  check("dois cliques, um pedido só", prompts() === 1 && opened().length === 1, `${prompts()} ${JSON.stringify(opened())}`);
  await open(false, () => powershell("Stop-Process -Name consent -Force"));
  await only("recusado: abre um só, sem administrador", "pessoa", 0);
  check("recusado: as boas-vindas entram sozinhas", await entered());
  check("recusado: não pede de novo", prompts() === 0);
  await click("Avançado");
  check("recusado: a leitura fica desligada e o botão aparece", service() === "" && (await shows("Ligar leitura", 40)), service());
  await picture("1-recusado");
}

async function standard() {
  await close();
  check("conta comum: instala", install("comum") === "0");
  await open(true, () => launch("comum"));
  await only("conta comum sem senha de administrador: abre um só, no perfil dela", "comum", 0);
  check("conta comum: a leitura fica desligada", service() === "", service());
  await picture("2-conta-comum");
  await close();
  // Aceito com a senha de outra conta, o app não pode ficar no perfil dela.
  const code = powershell(`(Start-Process '${appOf("pessoa")}\\Coolhead.exe' '--como-administrador S-1-5-21-1-2-3-1001' -PassThru -Wait).ExitCode`);
  check("sim dado por outra conta: devolve o lugar", code === "3", code);
}

async function accepted() {
  // Primeiro o que ficou aberto sem a permissão, depois o novo, com ela.
  admins("pergunta");
  launch("pessoa");
  await until(() => prompts() === 1, 40);
  powershell("Stop-Process -Name consent -Force");
  const old = await only("na abertura seguinte pede de novo, e recusar abre normal", "pessoa", 0);
  admins("aceita");
  launch("pessoa");
  await until(() => opened()[0]?.id !== old && opened().length === 1, 40);
  const id = await only("aceito com um já aberto: o novo toma o lugar, como administrador", "pessoa", 1);
  check("aceito: a leitura liga sozinha", await until(() => service() === "Running", 120), service());
  launch("pessoa");
  await sleep(4000);
  check("abrir de novo só mostra o que já está aberto", (await only("continua um só", "pessoa", 1)) === id);

  await close();
  await open(false, () => launch("pessoa"));
  await only("aceito: abre um só, como administrador", "pessoa", 1);
  await run('localStorage.removeItem("coolhead-abertura")');
  await run("location.reload()").catch(() => null);
  await sleep(3000);
  check("como administrador, as boas-vindas entram sozinhas", await entered());
  await click("Avançado");
  const state = await until(async () => ((await call("service_state")) === "current" ? "current" : null), 60);
  check("a tela sabe que a leitura ligou", state === "current" && !(await shows("Ligar leitura", 3)));
  await picture("3-administrador");
}

/** A IA pergunta como a pessoa, sem administrador, a um Coolhead que é administrador. */
function ask(user) {
  const file = `${HERE}\\pergunta-${user}.txt`;
  const line = (id, method, params) => JSON.stringify({ jsonrpc: "2.0", ...(id && { id }), method, params });
  writeFileSync(
    file,
    [
      line(1, "initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "teste", version: "1" } }),
      line(0, "notifications/initialized", {}),
      line(2, "tools/call", { name: "ver_sensores", arguments: {} }),
      "",
    ].join("\n"),
  );
  as(user, `${appOf(user)}\\coolhead-mcp.exe`, "", 40, file);
  return readFileSync(`${file}.saida`, "utf8").split("\n").find((text) => text.includes('"id":2')) ?? "";
}
/** Liga e desliga a conexão pela tela: um controle por vez, que recebe o foco, e o aviso para o leitor de tela. */
async function connectionScreen() {
  const screen = () =>
    run(`(() => {
      const button = [...document.querySelectorAll("main button, .section button")].some((item) => item.textContent.trim() === "Ligar conexão");
      const toggle = document.querySelector(".turn [role=switch]");
      const active = document.activeElement;
      const focus = active === toggle && toggle ? "chave" : active.textContent.trim() === "Ligar conexão" ? "botão" : "outro";
      const said = [...document.querySelectorAll("[role=status]")].map((item) => item.textContent.trim()).find((text) => text.startsWith("Conexão ")) ?? "";
      return [button && "botão", toggle && (toggle.checked ? "chave ligada" : "chave desligada")].filter(Boolean).join(" e ") + "; foco: " + focus + "; " + said;
    })()`);
  const becomes = async (what, expected) => check(what, await until(async () => (await screen()) === expected, 20), await screen());
  await click("Ajustes");
  await click("Conectar IA");
  await becomes("IA desligada: só o botão", "botão; foco: outro; ");
  await picture("4-ia-desligada");
  await click("Ligar conexão");
  await becomes("IA ligada: só a chave, com o foco e o aviso", "chave ligada; foco: chave; Conexão ligada");
  check("ligada de verdade", (await call("ai_info")).on === true);
  await picture("5-ia-ligada");
  await run('document.querySelector(".turn [role=switch]").click()');
  await becomes("IA desligada de novo: só o botão, com o foco e o aviso", "botão; foco: botão; Conexão desligada");
  check("desligada de verdade", (await call("ai_info")).on === false);
}

async function connections() {
  await connectionScreen();
  const mine = ask("pessoa");
  check("a IA da pessoa, sem administrador, chega ao app", mine.includes("está desligada no Coolhead"), mine);
  const other = ask("comum");
  check("a de outra conta não chega", other !== "" && !other.includes("está desligada no Coolhead"), other);
}

/** O que o Coolhead abre para a pessoa abre como ela abriria. */
async function programs() {
  const claude = "C:\\Users\\pessoa\\.local\\bin\\claude.exe";
  powershell(`
    New-Item -ItemType Directory (Split-Path '${claude}') -Force | Out-Null
    Add-Type -OutputType WindowsApplication -OutputAssembly '${claude}' -TypeDefinition @'
      static class Program {
        [System.Runtime.InteropServices.DllImport("shell32.dll")] static extern bool IsUserAnAdmin();
        static void Main(string[] args) {
          System.IO.File.AppendAllText(@"${HERE}\\claude.txt", System.Environment.UserName + " admin=" + IsUserAnAdmin() + " " + string.Join(" ", args) + "\\n");
        }
      }
'@
    # A área de trabalho passa a ser a da pessoa, como num PC comum.
    Set-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon' AutoRestartShell 0
    Stop-Process -Name explorer -Force`);
  as("pessoa", "C:\\Windows\\explorer.exe");
  await sleep(12_000);
  const answer = await call("connect_ai", { kind: "claude_code" });
  const log = `${HERE}\\claude.txt`;
  const seen = await until(() => existsSync(log) && readFileSync(log, "utf8"), 20);
  check("programa aberto pelo app administrador roda sem administrador", /pessoa admin=False mcp add/.test(seen ?? "") && !/admin=True/.test(seen), `${seen} ${JSON.stringify(answer)}`);
}

/** O Explorer da pessoa é um programa comum: o Windows barraria os recados dele a um administrador. */
async function corner() {
  check("administrador: o ícone volta com o Explorer", await until(() => look().icon.startsWith("sim"), 40), JSON.stringify(look()));
  taskbar();
  check("administrador: minimizar leva para perto do relógio", (await becomes("bandeja")).state === "bandeja", JSON.stringify(look()));
  writeFileSync(`${HERE}\\clique.ps1`, `\ufeff${TYPES}\n"$(${poke(LEFT_CLICK)}) $([Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(544))" | Set-Content '${HERE}\\clique.txt'`);
  as("pessoa", "powershell.exe", `-NoProfile -ExecutionPolicy Bypass -File ${HERE}\\clique.ps1`, 60);
  const sent = readFileSync(`${HERE}\\clique.txt`, "utf8").trim();
  check("administrador: o clique vindo de programa comum abre a janela", sent === "True False" && (await becomes("normal")).state === "normal", `${sent} ${JSON.stringify(look())}`);
  taskbar();
  await becomes("bandeja");
  launch("pessoa");
  check("administrador: abrir de novo pelo atalho traz a mesma", (await becomes("normal")).state === "normal" && opened().length === 1, JSON.stringify(look()));
}

async function leaving() {
  check("aberto antes de desinstalar", same(opened(), "pessoa", 1), JSON.stringify(opened()));
  as("pessoa", "C:\\Users\\pessoa\\AppData\\Local\\Coolhead\\Update.exe", "--uninstall --silent", 120);
  check("desinstalar fecha o app administrador", await until(() => !opened().length, 40), JSON.stringify(opened()));
  check("sem programa sobrando", await until(() => !existsSync(`${appOf("pessoa")}\\Coolhead.exe`), 40));
  check("sem serviço sobrando", await until(() => service() === "", 60), service());
  check("sem a escolha do instalador sobrando", choice("pessoa") === "", choice("pessoa"));
}

async function reinstalled() {
  check("instala sem a leitura", install("pessoa", '/TASKS=""') === "0" && choice("pessoa") === "0", choice("pessoa"));
  launch("pessoa");
  await only("sem a leitura: abre como administrador", "pessoa", 1);
  await sleep(10_000);
  check("quem desmarcou a leitura não ganha o serviço", service() === "", service());
  // Por cima, com o app administrador aberto: o instalador comum pede para ele fechar.
  check("instala por cima com o app administrador aberto", install("pessoa") === "0" && choice("pessoa") === "1", choice("pessoa"));
  launch("pessoa");
  await only("depois de reinstalar, abre como administrador", "pessoa", 1);
  check("marcada de novo, a leitura liga sozinha", await until(() => service() === "Running", 120), service());
}

await finish(async () => {
  accounts();
  admins("pergunta");
  check("instala sem pedir administrador", install("pessoa") === "0" && prompts() === 0);
  check("o instalador guarda a escolha e não liga o serviço", choice("pessoa") === "1" && service() === "", `${choice("pessoa")} ${service()}`);
  await refused();
  await standard();
  await accepted();
  await connections();
  await programs();
  await corner();
  await leaving();
  await reinstalled();
});
