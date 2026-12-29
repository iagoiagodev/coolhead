// Usa a aba Otimizações do Coolhead instalado como uma pessoa usaria e confere no Windows o que mudou.
// SÓ para máquina descartável com Windows 11: muda ajustes e cria ponto de restauração.
// node testar-ajustes.mjs <pasta do app> <pasta do resultado>
import { readFileSync, writeFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { check, click, finish, kill, open, picture, powershell, prepare, run, shows, sleep, text, uninstall, until } from "./tela.mjs";

const [, , app, out] = process.argv;
const RECORD = `${process.env.APPDATA}\\local.pcmon.desktop\\ajustes.json`;
prepare(app, out, "ajustes.txt");

// Lê sem passar pelo código do Coolhead.
const settings = () =>
  JSON.parse(
    powershell(`
      function Get-Value($Path, $Name, $Root = 'HKCU:') { (Get-ItemProperty "$Root\\$Path" -ErrorAction Ignore).$Name }
      $explorer = 'Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced'
      $mouse = 'Control Panel\\Mouse'
      $policies = 'SOFTWARE\\Policies\\Microsoft'
      ConvertTo-Json @{
        jogo = Get-Value 'Software\\Microsoft\\GameBar' 'AutoGameModeEnabled'
        gravacao = Get-Value 'Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR' 'HistoricalCaptureEnabled'
        mouse = "$(Get-Value $mouse 'MouseThreshold1') $(Get-Value $mouse 'MouseThreshold2') $(Get-Value $mouse 'MouseSpeed')"
        janela = Get-Value 'Software\\Microsoft\\DirectX\\UserGpuPreferences' 'DirectXUserGlobalSettings'
        recomendacoes = Get-Value $explorer 'Start_IrisRecommendations'
        extensoes = Get-Value $explorer 'HideFileExt'
        finalizar = Get-Value "$explorer\\TaskbarDeveloperSettings" 'TaskbarEndTask'
        animacoes = "$(Get-Value 'Control Panel\\Desktop' 'UserPreferencesMask')"
        ipv4 = Get-Value 'SYSTEM\\CurrentControlSet\\Services\\Tcpip6\\Parameters' 'DisabledComponents' 'HKLM:'
        entrega = Get-Value "$policies\\Windows\\DeliveryOptimization" 'DODownloadMode' 'HKLM:'
        diagnostico = Get-Value "$policies\\Windows\\DataCollection" 'AllowTelemetry' 'HKLM:'
        atividades = Get-Value "$policies\\Windows\\System" 'PublishUserActivities' 'HKLM:'
        localizacao = Get-Value "$policies\\Windows\\LocationAndSensors" 'DisableLocation' 'HKLM:'
        anuncios = Get-Value "$policies\\Windows\\AdvertisingInfo" 'DisabledByGroupPolicy' 'HKLM:'
      }`),
  );
const same = (what, expected) => {
  const now = settings();
  check(what, isDeepStrictEqual(now, expected), JSON.stringify(now));
};
const points = () =>
  Number(powershell("@(Get-ComputerRestorePoint | Where-Object Description -like 'Coolhead*').Count"));

const TOTAL = 14;
const GROUPS = [
  ["Recomendado", "Jogos", 4],
  ["Recomendado", "Desempenho", 1],
  ["Recomendado", "Privacidade", 4],
  ["Recomendado", "Menu e barra", 3],
  ["Avançado", "Desempenho", 1],
  ["Avançado", "Rede", 1],
];
/** Os cinco que são políticas do Windows, com o nome na tela e o valor que cada um põe. */
const POLICIES = [
  ["entrega", "Não enviar atualizações para outros PCs", 0],
  ["diagnostico", "Enviar só os dados de diagnóstico exigidos", 1],
  ["atividades", "Não guardar o histórico de atividades", 0],
  ["localizacao", "Desligar a localização", 1],
  ["anuncios", "Desligar o código de anúncios", 1],
];
/** Aperta o botão com este nome para o leitor de tela. */
const press = (label) =>
  run(`(() => {
    const button = [...document.querySelectorAll("button")].find((item) => item.getAttribute("aria-label") === ${JSON.stringify(label)});
    if (!button || button.disabled) return false;
    button.click();
    return true;
  })()`);
const chosenText = () => run(`document.querySelector(".choices footer p").textContent`);

/** A prévia e os botões de marcar não mudam o Windows. */
async function previews(before) {
  await click("Menu e barra");
  check("prévia abre sem marcar nada", await press("Ver antes e depois: Tirar recomendações do menu Iniciar"));
  await sleep(500);
  const seen = await run(`document.querySelector("dialog")?.innerText ?? ""`);
  check("prévia mostra os dois lados", ["Agora", "Depois", "Desligadas"].every((word) => seen.includes(word)), seen);
  check("prévia tem desenho dos dois lados", (await run(`document.querySelectorAll("dialog svg[viewBox='0 0 300 170']").length`)) === 2);
  await picture("0-previa");
  await click("Fechar");
  await click("Marcar recomendados");
  const total = Number.parseInt(await chosenText());
  check("marcar recomendados escolhe em vários grupos", total >= 8, `${total}`);
  await click("Ver antes e depois");
  check("prévia do conjunto", (await run(`document.querySelectorAll("dialog section").length`)) === total);
  await picture("0-previa-conjunto");
  await click("Fechar");
  await click("Limpar escolha");
  check("limpar escolha", (await chosenText()) === "Nada escolhido");
  same("prévia e escolha não mudam nada", before);
}
/** Escolhe tudo o que dá para escolher, passando por cada grupo. */
async function choose(photo) {
  let all = 0;
  for (const [level, group, total] of GROUPS) {
    await click(level);
    await click(group);
    const found = await run(
      `(() => { const list = document.querySelectorAll(".choices input"); list.forEach((item) => item.click()); return list.length; })()`,
    );
    if (found !== total) check(`ajustes em ${group}`, false, `${found}`);
    all += found;
    await sleep(300);
    if (photo) await picture(`1-${group.toLowerCase().replaceAll(" ", "-")}`);
  }
  return all;
}
/** Aplica e espera a tela contar `TOTAL` ligados. */
const applied = async () => {
  await click("O que mudou");
  const done = await shows(`${TOTAL} ajustes ligados`, 180);
  return !!done;
};

async function openTweaks(first) {
  await open(first);
  await click("Otimizações");
  if (!(await until(() => run(`!!document.querySelector(".choices li")`), 60))) throw Error("a lista não apareceu");
}

/** Aperta um botão da caixa de aviso do Windows com este texto. Sem `button`, fecha: é o OK de quem só avisa. */
function answer(content, button = 0) {
  return powershell(`
    Add-Type -Namespace Win -Name Box -MemberDefinition @'
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string title);
      [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetDlgItemText(IntPtr box, int id, System.Text.StringBuilder text, int size);
      [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr a, IntPtr b);
'@
    foreach ($i in 1..60) {
      $box = [Win.Box]::FindWindowEx(0, 0, '#32770', 'Coolhead')
      $text = New-Object Text.StringBuilder 2000
      if ($box -ne 0) { [void][Win.Box]::GetDlgItemText($box, 0xFFFF, $text, 2000) }
      if ("$text" -like '*${content}*') { [void][Win.Box]::PostMessage($box, ${button ? 0x111 : 0x10}, ${button}, 0); "$text"; break }
      Start-Sleep -Milliseconds 500
    }`);
}

async function main() {
  // Parte de um Windows com tudo ligado, para ter o que mudar.
  powershell(`
    $key = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR'
    if (-not (Test-Path $key)) { New-Item $key -Force | Out-Null }
    Set-ItemProperty $key HistoricalCaptureEnabled 1 -Type DWord
    Set-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced HideFileExt 1 -Type DWord
    Add-Type -Namespace Win -Name Look -MemberDefinition @'
      [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint a, IntPtr b, uint flags);
'@
    [void][Win.Look]::SystemParametersInfo(0x1043, 0, 1, 3)
    # Duas políticas começam com um valor e as outras sem nenhum: desfazer tem de voltar aos dois casos.
    $policies = 'HKLM:\\SOFTWARE\\Policies\\Microsoft'
    foreach ($path in "$policies\\Windows\\DeliveryOptimization", "$policies\\Windows\\DataCollection") {
      if (-not (Test-Path $path)) { New-Item $path -Force | Out-Null }
    }
    Set-ItemProperty "$policies\\Windows\\DeliveryOptimization" DODownloadMode 1 -Type DWord
    Set-ItemProperty "$policies\\Windows\\DataCollection" AllowTelemetry 3 -Type DWord
    Remove-ItemProperty "$policies\\Windows\\System" PublishUserActivities -ErrorAction Ignore
    Remove-ItemProperty "$policies\\Windows\\LocationAndSensors" DisableLocation -ErrorAction Ignore
    Remove-ItemProperty "$policies\\Windows\\AdvertisingInfo" DisabledByGroupPolicy -ErrorAction Ignore
    exit 0`);
  const before = settings();
  check("antes", true, JSON.stringify(before));

  await openTweaks(true);
  await previews(before);
  const chosen = await choose(true);
  check("os quatorze ajustes na lista", chosen === TOTAL, `${chosen}`);
  await click("Placa de vídeo");
  const offered = await run(`document.querySelectorAll(".choices input").length`);
  const explains = (await text()).includes("só funcionam em placas NVIDIA");
  check("sem placa NVIDIA: explica e não oferece", explains && offered === 0, `${offered}`);
  await picture("1-placa-de-video");
  await click("Aplicar");
  same("escolher não muda nada", before);
  await picture("2-confirma");
  await click("Criar ponto e aplicar");
  check("proteção desligada: pergunta", await shows("Nada foi mudado ainda", 120));
  await picture("3-protecao");
  same("proteção desligada: nada mudou", before);
  check("proteção desligada: nenhum ponto", points() === 0);

  await click("Ligar proteção e tentar de novo");
  check("aplica os quatorze", await applied());
  await picture("4-aplicado");
  const mask = before.animacoes.split(" ").map(Number);
  // O bit das animações nas janelas.
  mask[4] &= ~2;
  const after = {
    jogo: 1,
    gravacao: 0,
    mouse: "0 0 0",
    janela: `${before.janela ?? ""}SwapEffectUpgradeEnable=1;`,
    recomendacoes: 0,
    extensoes: 0,
    finalizar: 1,
    animacoes: mask.join(" "),
    ipv4: (before.ipv4 ?? 0) | 0x20,
    ...Object.fromEntries(POLICIES.map(([id, , value]) => [id, value])),
  };
  same("o Windows guardou os quatorze", after);
  check("ponto de restauração na lista do Windows", points() === 1);

  const mode = powershell("(Get-DOConfig -ErrorAction Ignore).DownloadMode");
  console.log(`Entrega de atualizações, segundo o Windows: ${mode}`);

  // Cada política sozinha volta ao valor dela, sem levar as outras.
  const partly = { ...after };
  for (const [id, name] of POLICIES) {
    if (!(await until(() => press(`Desfazer: ${name}`), 30))) throw Error(`sem Desfazer: ${name}`);
    partly[id] = before[id];
    await until(() => isDeepStrictEqual(settings(), partly), 30);
    same(`desfaz só este: ${name}`, partly);
  }
  check("os outros continuam ligados", await shows(`${TOTAL - POLICIES.length} ajustes ligados`, 30));

  powershell("Set-ItemProperty HKCU:\\Software\\Microsoft\\GameBar AutoGameModeEnabled 0 -Type DWord");
  await click("Desfazer tudo");
  check("outro programa mudou: pergunta", await shows("Outro programa mudou isto depois"));
  await picture("5-outro-programa");
  same("antes da resposta, nada volta", { ...partly, jogo: 0 });
  await click("Voltar mesmo assim");
  check("desfaz tudo", await shows("Nenhum ajuste ligado pelo Coolhead", 60));
  await picture("6-desfeito");
  same("tudo como antes", before);

  // Queda no meio: o registro diz "ia mudar", o valor já mudou e o app morreu.
  await click("Voltar aos ajustes");
  await choose();
  await click("Aplicar");
  await click("Criar ponto e aplicar");
  check("aplica de novo no mesmo dia", await applied());
  check("segundo ponto criado", points() === 2);
  same("valores aplicados de novo", after);
  kill();
  const record = readFileSync(RECORD, "utf8");
  writeFileSync(RECORD, record.replace(/"on"/g, '"pending"'));
  await sleep(3000);
  await openTweaks();
  check("avisa que resolveu a queda", await shows("ficou pela metade"));
  await picture("7-recuperado");
  // Os do PC inteiro pedem administrador para voltar, então esperam a pessoa.
  const waiting = Object.fromEntries(["ipv4", ...POLICIES.map(([id]) => id)].map((id) => [id, after[id]]));
  same("depois da queda, só os de administrador ficam", { ...before, ...waiting });
  await click("O que mudou");
  await click("Desfazer tudo");
  check("desfaz o que ficou", await shows("Nenhum ajuste ligado pelo Coolhead", 60));
  same("depois da queda, tudo como antes", before);

  await click("Voltar aos ajustes");

  // Desinstalar com ajustes ligados: pergunta, e só desfaz com o sim.
  await choose();
  await click("Aplicar");
  await click("Criar ponto e aplicar");
  check("aplica antes de desinstalar", await applied());
  kill();
  await sleep(2000);
  check("desinstala", uninstall() === "0");
  const question = answer("Quer desfazer agora", 6);
  check("ao desinstalar, pergunta dos ajustes", question.includes("Aceleração do mouse") && question.includes("IPv4") && question.includes("Localização"), question);
  check("conta que desfez", answer("tudo voltou ao que era antes") !== "");
  same("desinstalado, tudo como antes", before);
  const left = () =>
    powershell(`Test-Path "$env:TEMP\\Coolhead-desinstalar", "$env:LOCALAPPDATA\\Coolhead\\current\\Coolhead.exe"`);
  check("sem cópia nem programa sobrando", await until(() => !left().includes("True"), 30), left());
}

await finish(main);
