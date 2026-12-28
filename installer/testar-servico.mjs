// Quem vem da 0.3.0 com o serviço antigo: o convite, a recusa e a atualização. SÓ para máquina descartável.
// node testar-servico.mjs <pasta do app já atualizado> <pasta do resultado>
import { existsSync } from "node:fs";
import { check, click, finish, kill, open, picture, powershell, prepare, run, shows, sleep, text, until } from "./tela.mjs";

const [, , app, out] = process.argv;
const CARD = "Atualizar a leitura do PC";
const PRESENTMON = `${process.env.ProgramFiles}\\Coolhead\\PresentMon-2.6.1-x64.exe`;
prepare(app, out, "servico.txt");

const service = () => powershell(`"$((Get-CimInstance Win32_Service -Filter "Name='CoolheadSensores'") | ForEach-Object { "$($_.State) $($_.PathName)" })"`);
const isOld = () => service().startsWith("Running") && service().endsWith(" servico");
async function reopen(limited) {
  kill();
  await sleep(2000);
  await open(false, limited);
}

await finish(async () => {
  check("começa com o serviço antigo", isOld(), service());
  await open(false, true);
  // Quem nunca passou das boas-vindas passa agora.
  if (await until(async () => (await text()).includes("Abrir o Coolhead"), 10)) await click("Abrir o Coolhead");
  // As novidades da versão vêm antes do convite.
  if (await shows("Novo no", 5)) await click("Fechar");
  check("convite aparece", await shows(CARD, 30));
  await picture("1-convite");
  await click("Agora não");
  check("recusar fecha o convite", !(await text()).includes(CARD));
  await reopen(true);
  await sleep(8000);
  check("não pergunta de novo", !(await text()).includes(CARD));
  check("recusado, o serviço antigo continua", isOld(), service());
  await click("Avançado");
  check("a pessoa ainda pode ligar depois", await shows("Ligar leitura", 20));
  await picture("2-recusado");

  // Outra versão pergunta de novo. A máquina de teste só dá a permissão a quem já é administrador.
  await run(`localStorage.removeItem("coolhead-servico-recusado")`);
  await reopen(false);
  check("convite de volta", await shows(CARD, 30));
  await click("Atualizar");
  check("serviço atualizado", await until(() => /^Running.* servico 2$/.test(service()), 60), service());
  check("PresentMon ao lado do serviço", existsSync(PRESENTMON));
  check("convite some", await until(async () => !(await text()).includes(CARD), 20));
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
