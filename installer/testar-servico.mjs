// Quem vem de uma versão com o serviço antigo: o convite, a recusa e a atualização. SÓ para máquina descartável.
// node testar-servico.mjs <pasta do app já atualizado> <pasta do resultado>
import { existsSync } from "node:fs";
import { check, click, entered, finish, kill, open, picture, powershell, prepare, run, shows, sleep, text, until } from "./tela.mjs";

const [, , app, out] = process.argv;
const CARD = "Atualizar a leitura do PC";
const PRESENTMON = `${process.env.ProgramFiles}\\Coolhead\\PresentMon-2.6.1-x64.exe`;
prepare(app, out, "servico.txt");

const service = () => powershell(`"$((Get-CimInstance Win32_Service -Filter "Name='CoolheadSensores'") | ForEach-Object { "$($_.State) $($_.PathName)" })"`);
const isOld = () => service().startsWith("Running") && / servico( 2)?$/.test(service());
async function reopen(limited) {
  kill();
  await sleep(2000);
  await open(false, limited);
}

await finish(async () => {
  check("começa com o serviço antigo", isOld(), service());
  await open(false, true);
  check("passa das boas-vindas", await entered());
  // As novidades da versão vêm antes do convite.
  if (await shows("Novo no", 5)) await click("Fechar");
  check("convite aparece", await shows(CARD, 30));
  await click("Avançado");
  const buttons = () => run('[...document.querySelectorAll("button")].filter((item) => /(Ligar|Atualizar) leitura/.test(item.textContent)).length');
  await sleep(8000);
  check("um botão só para a leitura", (await buttons()) === 1, `${await buttons()}`);
  await picture("1-convite");
  await click("Agora não");
  check("recusar fecha o convite", !(await text()).includes(CARD));
  await reopen(true);
  await sleep(8000);
  check("não pergunta de novo", !(await text()).includes(CARD));
  check("recusado, o serviço antigo continua", isOld(), service());
  await click("Avançado");
  check("a pessoa ainda pode ligar depois", (await shows("Atualizar leitura", 20)) && !(await text()).includes("Ligar leitura"));
  await picture("2-recusado");

  // Mesmo recusado antes: com o app aberto como administrador, não há o que perguntar.
  await reopen(false);
  check("aberto como administrador, atualiza o serviço sozinho", await until(() => /^Running.* servico 3$/.test(service()), 60), service());
  check("PresentMon ao lado do serviço", existsSync(PRESENTMON));
  check("sem convite", await until(async () => !(await text()).includes(CARD), 20));
  await reopen(true);
  await sleep(8000);
  check("atualizado, não convida mais", !(await text()).includes(CARD));
  const parent = () => powershell(`
    Get-CimInstance Win32_Process -Filter "Name like 'PresentMon%'" |
      ForEach-Object { (Get-CimInstance Win32_Process -Filter "ProcessId=$($_.ParentProcessId)").Name }`);
  check("o serviço novo mede o FPS", await until(() => parent() === "coolhead-sensores.exe", 30), parent());
  await click("Avançado");
  await sleep(2000);
  await picture("3-atualizado");
});
