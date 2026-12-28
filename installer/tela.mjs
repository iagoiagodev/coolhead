// Abre o Coolhead instalado e usa a tela como uma pessoa usaria. SÓ para máquina descartável.
import { execFileSync, spawn } from "node:child_process";
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";

if (!process.env.GITHUB_ACTIONS) throw Error("só roda numa máquina descartável do GitHub Actions");
const PORT = 9222;
// Herdado do PowerShell 7, este caminho esconde os módulos do PowerShell do Windows.
delete process.env.PSModulePath;
let app;
export let out;
let summary;
let bad = 0;

/** `folder` é a pasta do app; `result`, a que recebe o resumo e os prints. */
export function prepare(folder, result, file) {
  [app, out, summary] = [folder, result, `${result}/${file}`];
  mkdirSync(out, { recursive: true });
  // Abre a porta de teste da parte visual. O WebView2 ignora a variável de ambiente em programa de administrador.
  powershell(`
    $key = 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments'
    New-Item $key -Force | Out-Null
    Set-ItemProperty $key Coolhead.exe '--remote-debugging-port=${PORT}'`);
}

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
export function check(what, ok, detail = "") {
  if (!ok) bad++;
  const line = `${ok ? "ok   " : "FALHA"}  ${what}  ${detail}`;
  console.log(line);
  appendFileSync(summary, `${line}\n`);
}
export async function until(test, seconds) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await sleep(500)) {
    const value = await test();
    if (value) return value;
  }
  return null;
}
/** `quiet` não lê a resposta: um programa que fica aberto seguraria a leitura. */
export const powershell = (command, quiet) =>
  execFileSync("powershell.exe", ["-NoProfile", "-Command", `[Console]::OutputEncoding = [Text.Encoding]::UTF8\n${command}`], {
    encoding: "utf8",
    stdio: quiet ? "ignore" : ["ignore", "pipe", "inherit"],
    timeout: 600_000,
  })?.trim();

/** Cria um programa nosso, que anota numa linha de `<caminho>.txt` cada vez que abre e fica aberto. */
export const program = (path, name) =>
  powershell(`
    Add-Type -OutputType WindowsApplication -OutputAssembly '${path}' -TypeDefinition @'
      [assembly: System.Reflection.AssemblyTitle("${name}")]
      static class Program {
        static void Main() {
          string self = System.Reflection.Assembly.GetExecutingAssembly().Location;
          System.IO.File.AppendAllText(self + ".txt", "abriu\\n");
          System.Threading.Thread.Sleep(System.Threading.Timeout.Infinite);
        }
      }
'@`);

/**
 * O FPS é o do programa que a pessoa está usando, e o Windows só deixa passar na frente quem acabou de receber
 * uma tecla. Vale a pena de novo a cada vez que o Coolhead abre, porque ele abre na frente.
 */
export function front() {
  const seen = powershell(`
    Add-Type -Namespace Win -Name Front -MemberDefinition @'
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string type, string title);
      [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
      [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);
      [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
      [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
'@
    foreach ($i in 1..40) {
      $window = [Win.Front]::FindWindow('CoolheadAlvo', [NullString]::Value)
      if ($window -ne 0 -and [Win.Front]::GetForegroundWindow() -eq $window) { 'na frente'; break }
      [Win.Front]::keybd_event(0x12, 0, 0, 0)
      [Win.Front]::keybd_event(0x12, 0, 2, 0)
      if ($window -ne 0) { [void][Win.Front]::SetForegroundWindow($window) }
      # Um menu do Windows aberto segura a frente: Esc fecha.
      if ($i -eq 12) { [Win.Front]::keybd_event(0x1B, 0, 0, 0); [Win.Front]::keybd_event(0x1B, 0, 2, 0) }
      Start-Sleep -Milliseconds 250
      if ($i -eq 40) {
        $other = [Win.Front]::GetForegroundWindow()
        $name = [Text.StringBuilder]::new(200)
        [void][Win.Front]::GetClassName($other, $name, 200)
        $process = [uint32]0
        [void][Win.Front]::GetWindowThreadProcessId($other, [ref]$process)
        "janela do jogo: $window; na frente: $other $name $((Get-Process -Id $process -ErrorAction Ignore).Name)"
      }
    }`);
  if (seen === "na frente") return true;
  console.log(seen);
  return false;
}

let page;
/**
 * Abre o app e entra na tela dele. `first` espera as boas-vindas acabarem sozinhas.
 * `limited` abre como numa conta comum: na máquina de teste, tudo é administrador. Uma função abre de outro jeito.
 */
export async function open(first, limited) {
  if (typeof limited === "function") limited();
  else if (limited) execFileSync("runas.exe", ["/machine:amd64", "/trustlevel:0x20000", `"${app}\\Coolhead.exe"`]);
  else spawn(`${app}\\Coolhead.exe`, { detached: true, stdio: "ignore" }).unref();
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
  // A janela aparece na lista antes de a página dela chegar, e o que se põe na página vazia se perde.
  const ready = 'document.readyState === "complete" && !!window.__TAURI_INTERNALS__ && !!document.querySelector("button")';
  if (!(await until(() => run(ready), 60))) throw Error("a tela do Coolhead não carregou");
  if (first) check("as boas-vindas entram no app sozinhas", await entered());
}
/** Já passou das boas-vindas, sem clique nenhum. */
export const entered = () => until(() => run('!!localStorage.getItem("coolhead-abertura") && !!document.querySelector("nav")'), 40);
export const run = async (expression) =>
  (await page("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }))?.result?.value;
export async function click(text) {
  const found = await until(
    () =>
      run(`(() => {
        const button = [...document.querySelectorAll("button, .pills label")]
          .findLast((item) => item.textContent.trim().startsWith(${JSON.stringify(text)}) && !item.disabled);
        button?.click();
        return !!button;
      })()`),
    30,
  );
  if (!found) throw Error(`não achei o botão ${text}`);
  await sleep(500);
}
export const text = () => run("document.body.innerText");
export const shows = (what, seconds = 30) => until(async () => (await text()).includes(what), seconds);
export async function picture(name) {
  const { data } = await page("Page.captureScreenshot", { format: "png" });
  writeFileSync(`${out}/${name}.png`, Buffer.from(data, "base64"));
}
/** Chama o app do mesmo jeito que a tela chama. Devolve o texto do erro, se der erro. */
export const call = (command, args = {}) =>
  run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}).catch((error) => "erro: " + error)`);
export const kill = () => execFileSync("taskkill", ["/f", "/im", "Coolhead.exe"]);
/** Desinstala como o Windows faz, sem esperar o que o app deixa rodando por fora. */
export const uninstall = () =>
  powershell(`
    $process = Start-Process "$env:LOCALAPPDATA\\Coolhead\\Update.exe" '--uninstall', '--silent' -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit(120000)) { throw 'a desinstalação travou' }
    $process.ExitCode`);

/** Roda o roteiro, mostra o que houver na tela se ele parar e sai com 1 se algo falhou. */
export async function finish(main) {
  try {
    await main();
  } catch (error) {
    check("roteiro", false, `${error?.stack ?? error}`);
    console.log(
      powershell("Get-CimInstance Win32_Process -Filter \"Name='Coolhead.exe' or Name='msedgewebview2.exe'\" | ForEach-Object CommandLine"),
    );
    if (page) await Promise.race([picture("erro"), sleep(5000)]);
  }
  try {
    kill();
  } catch {
    // Já estava fechado.
  }
  process.exit(bad ? 1 : 0);
}
