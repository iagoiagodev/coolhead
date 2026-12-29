// Faz o papel da IA e o da pessoa: o plano chega pelo coolhead-mcp.exe e só vale com o clique no cartão.
// SÓ para máquina descartável com Windows 11: muda ajustes e cria ponto de restauração.
// node testar-ia.mjs <pasta do app> <pasta do resultado>
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { call, check, click, finish, open, picture, powershell, prepare, run, shows, sleep, until } from "./tela.mjs";

const [, , app, out] = process.argv;
prepare(app, out, "ia.txt");

// Lê sem passar pelo código do Coolhead.
const settings = () =>
  powershell(`
    $user = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion'
    "$((Get-ItemProperty "$user\\GameDVR").HistoricalCaptureEnabled) $((Get-ItemProperty "$user\\Explorer\\Advanced").HideFileExt) $((Get-ItemProperty 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\DeliveryOptimization').DODownloadMode)"`);
const same = (what, expected) => {
  const now = settings();
  check(what, now === expected, now);
};

/** Uma IA conectada, do jeito que ela abre o programa. */
function connect(name) {
  const mcp = spawn(`${app}\\coolhead-mcp.exe`, { stdio: ["pipe", "pipe", "ignore"] });
  const waiting = new Map();
  let last = 0;
  createInterface({ input: mcp.stdout }).on("line", (line) => {
    const { id, result, error } = JSON.parse(line);
    waiting.get(id)?.(result ?? { isError: true, content: [{ text: `erro: ${error?.message}` }] });
  });
  const send = (message) => mcp.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
  const ask = (method, params) =>
    new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error(`${method} sem resposta`)), 60_000);
      waiting.set(++last, (result) => (clearTimeout(timer), resolve(result)));
      send({ id: last, method, params });
    });
  return {
    async start() {
      await ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name, version: "1" } });
      send({ method: "notifications/initialized" });
    },
    tools: async () => (await ask("tools/list", {})).tools.map((tool) => tool.name).sort(),
    async tool(name, args = {}) {
      const { content, isError } = await ask("tools/call", { name, arguments: args });
      return { ok: !isError, text: content[0].text };
    },
    end: () => mcp.kill(),
  };
}
const plan = (...items) => ({ itens: items.map(([ajuste, motivo]) => ({ ajuste, motivo })) });
const GOOD = plan(
  ["gravacao", "Você não usa a gravação. Veja https://exemplo.com <b>agora</b>"],
  ["extensoes", "m".repeat(5000)],
  ["entrega", "Você joga online"],
);
const request = async () => (await call("ai_info")).request;
const refused = async (ai, what, args) => {
  const { ok, text } = await ai.tool("propor_plano", args);
  check(what, !ok && !(await request()), text);
};

/** Fala direto com o canal do Coolhead, sem passar pelo programa da IA. */
const forge = (question) =>
  powershell(`
    $name = 'CoolheadIA-' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $pipe = New-Object IO.Pipes.NamedPipeClientStream '.', $name, 'InOut'
    try {
      $pipe.Connect(5000)
      $bytes = [Text.Encoding]::UTF8.GetBytes('${JSON.stringify({ client: { name: "Coolhead", from_openbot: false }, question })}' + "\`n")
      $pipe.Write($bytes, 0, $bytes.Length)
      $pipe.Flush()
      $buffer = New-Object byte[] 4096
      $read = $pipe.ReadAsync($buffer, 0, 4096)
      if ($read.Wait(5000)) { [Text.Encoding]::UTF8.GetString($buffer, 0, $read.Result) } else { 'sem resposta' }
    } catch { "fechou: $($_.Exception.GetBaseException().Message)" } finally { $pipe.Dispose() }`);

async function main() {
  powershell(`
    $user = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion'
    $policy = 'HKLM:\\SOFTWARE\\Policies\\Microsoft\\Windows\\DeliveryOptimization'
    foreach ($key in "$user\\GameDVR", $policy) { if (-not (Test-Path $key)) { New-Item $key -Force | Out-Null } }
    Set-ItemProperty "$user\\GameDVR" HistoricalCaptureEnabled 1 -Type DWord
    Set-ItemProperty "$user\\Explorer\\Advanced" HideFileExt 1 -Type DWord
    Set-ItemProperty $policy DODownloadMode 1 -Type DWord`);
  same("antes", "1 1 1");
  await open(true);
  const ai = connect("teste");
  await ai.start();
  const tools = await ai.tools();
  check("a IA não tem ferramenta para aplicar, desfazer ou aprovar", [...tools].sort().join(" ") === "andamento_do_plano andamento_do_teste pedir_teste propor_plano ver_ajustes ver_partidas ver_pecas ver_programas ver_sensores ver_testes", tools.join(" "));
  await refused(ai, "conexão desligada: recusa", GOOD);

  await call("set_ai_on", { on: true });
  const list = JSON.parse((await ai.tool("ver_ajustes")).text);
  const can = list.ajustes.filter((item) => item.pode_propor).map((item) => item.ajuste);
  check("a IA lê os quatorze ajustes", list.ajustes.length === 14, can.join(" "));
  check("e os três da prova podem entrar", ["gravacao", "extensoes", "entrega"].every((name) => can.includes(name)));

  await refused(ai, "fora da lista: recusa", plan(["gravacao", "a"], ["reg delete HKLM", "a"]));
  for (const tweak of ["placa-energia", "placa-clock", "placa-nucleo", "placa-ventoinha"]) {
    await refused(ai, `${tweak}: recusa`, plan([tweak, "a"]));
  }
  await refused(ai, "repetido: recusa", plan(["gravacao", "a"], ["gravacao", "b"]));
  await refused(ai, "sem motivo: recusa", plan(["gravacao", " \u200b "]));
  await refused(ai, "vazio: recusa", plan());
  await refused(ai, "mil itens: recusa", plan(...Array(1000).fill(["gravacao", "a"])));

  const sent = await ai.tool("propor_plano", GOOD);
  check("plano certo chega ao Coolhead", sent.ok, sent.text);
  check("o cartão aparece", await shows("Aplicar 3 ajustes?"));
  await picture("1-plano");
  const reasons = (await request()).items.map((item) => item.reason);
  check("link sai e o texto enorme é cortado", reasons[0].includes("(link removido)") && !reasons[0].includes("://") && reasons[1].length <= 200, reasons[0]);
  check("a formatação aparece como letra", (await run(`document.querySelectorAll(".plan-items li b b, .plan-items a").length`)) === 0);
  const more = await ai.tool("propor_plano", GOOD);
  check("segundo pedido com um na tela: recusa", !more.ok, more.text);

  const { id } = await request();
  for (const kind of ["apply_plan", "answer", "undo"]) {
    const said = forge({ kind, id, allow: true, chosen: ["gravacao"] });
    check(`outro programa manda ${kind} pelo canal: nada`, (await request())?.id === id, said);
  }
  const other = connect("outra");
  await other.start();
  const spied = await other.tool("andamento_do_plano");
  check("outra IA não vê o plano desta", !spied.ok, spied.text);
  other.end();
  same("sem clique, nada mudou", "1 1 1");

  await click("Ver antes e depois");
  await picture("2-previa");
  await click("Fechar");
  await run(`document.querySelectorAll('.plan-items [type="checkbox"]')[1].click()`);
  await click("Aplicar 2");
  check("proteção desligada: pergunta de novo no cartão", await shows("Nada foi mudado ainda", 120));
  await picture("3-protecao");
  same("e nada mudou", "1 1 1");
  await click("Ligar proteção e aplicar");
  const done = await until(async () => {
    const { text } = await ai.tool("andamento_do_plano");
    return text.startsWith("A pessoa aplicou") && text;
  }, 180);
  check("a IA fica sabendo o que entrou e o que saiu", !!done && done.includes("aplicou: gravacao, entrega.") && done.includes("tirou do plano: extensoes."), `${done}`);
  same("só os dois marcados mudaram", "0 1 0");
  const points = powershell("@(Get-ComputerRestorePoint | Where-Object Description -like 'Coolhead*').Count");
  check("ponto de restauração criado antes", points === "1", points);
  await click("O que mudou");
  check("a tela mostra os dois ligados, com Desfazer", await shows("2 ajustes ligados", 60));
  await sleep(1000);
  await picture("4-aplicado");

  await refused(ai, "o que já está ligado não entra de novo", plan(["gravacao", "a"]));
  check("depois de um sim, pode propor outro", (await ai.tool("propor_plano", plan(["extensoes", "Mostra o tipo do arquivo"]))).ok);
  await shows("Aplicar 1 ajuste?");
  await sleep(1200);
  await click("Recusar");
  const no = await ai.tool("andamento_do_plano");
  check("a IA fica sabendo da recusa", no.text.startsWith("A pessoa recusou"), no.text);
  let shown = 0;
  for (let i = 0; i < 20; i++) if ((await ai.tool("propor_plano", plan(["extensoes", "de novo"]))).ok) shown++;
  check("vinte pedidos seguidos depois do não: nenhum aparece", shown === 0 && !(await request()));
  same("recusar não muda nada", "0 1 0");

  await click("Desfazer tudo");
  check("a pessoa desfaz", await until(() => settings() === "1 1 1", 60), settings());
  const log = readFileSync(`${process.env.APPDATA}\\local.pcmon.desktop\\ia-pedidos.jsonl`, "utf8");
  check("o registro guarda os pedidos", log.trim().split("\n").length >= 2);
  ai.end();
}
await finish(main);
