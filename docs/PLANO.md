# Plano do app (nome de código: pcmon)

## Arquitetura

| Parte | Pasta | Função |
|---|---|---|
| Núcleo | `crates/pcmon-core` | Lê sensores e informações do PC. Não sabe nada de tela. |
| Terminal | `crates/pcmon-cli` | Protótipo e diagnóstico: `info`, `watch`, JSON e CSV. |
| Janela | `app` | Tauri 2 (Rust) com React e TypeScript. |

Tauri 2 estável, não a versão 3 (ainda alfa em dezembro de 2026).

Regra: sensor sem leitura é `None`/`null`, nunca zero nem estimativa escondida.

## Sensores neste PC

| Dado | Fonte | Precisa de admin? | Estado |
|---|---|---|---|
| CPU: uso e clock, total e por thread | Contadores do Windows (PDH) | Não | Funciona |
| RAM: usada, livre, total | Windows | Não | Funciona |
| GPU: uso, temperatura, clocks, VRAM, ventoinha | NVML (vem com o driver NVIDIA) | Não | Funciona |
| GPU: consumo | Amostras da NVML | Não | Funciona |
| Discos: atividade, leitura, escrita | Contadores do Windows (PDH) | Não | Funciona |
| Rede: download e upload | Contadores do Windows (PDH) | Não | Funciona |
| CPU, placa-mãe, BIOS, pentes de RAM, discos | CPUID e WMI | Não | Funciona |
| FPS e tempo de quadro | Intel PresentMon (MIT) | Sim, ou grupo "Performance Log Users" | A fazer |
| Temperatura e saúde dos discos | Windows Storage | Sim (negado sem admin no teste) | A fazer |
| CPU: temperatura e consumo | Driver de kernel (PawnIO) | Sim, para instalar | Aprovado, a fazer |
| Placa-mãe: ventoinhas, tensões, temperaturas | Driver de kernel (PawnIO) | Sim, para instalar | Aprovado, a fazer |
| RAM: latências (CL, tRCD...) | Driver de kernel (PawnIO) | Sim, para instalar | A investigar |

Notas de medição:

- Uso de CPU é o tempo ocupado (`% Processor Time`), conferido contra `GetSystemTimes`.
  `% Processor Utility` mostrava valores bem maiores com o turbo ativo.
- A RTX 4060 não responde à leitura direta de consumo. Usamos a média das amostras do driver.

## PawnIO: prós e contras

Decisão em 27/12/2026: usar o PawnIO, se não houver opção melhor. O SDK de monitoramento
da AMD só cobre Ryzen e Threadripper e não foi possível confirmar a licença dele.

- A favor: assinado, usado pelo LibreHardwareMonitor no lugar do WinRing0, só executa
  módulos assinados.
- Contra: é um driver de kernel, precisa de admin para instalar, e o anti-cheat da FACEIT
  já bloqueou versões antigas (relatos de usuários; a 2.1.0 trocou a assinatura).
- Licença: o código do driver é GPL-2.0 com exceção para programas que falam com ele só por
  device IO control, e os módulos são LGPL-2.1. O instalador oficial pode ser redistribuído, mas
  o autor recomenda mandar o usuário baixar em pawnio.eu. Revisar tudo antes de distribuir.
- A confirmar na implementação: se o app precisa rodar como administrador para usar o driver.
- Sem ele, o app funciona e mostra "sem leitura" nesses campos.

WinRing0 e parecidos estão fora do projeto.

## Etapas

1. Núcleo, terminal e janela provisória (feito).
2. FPS com PresentMon, histórico e gravação de logs.
3. Telas do app: modo Simples e modo Avançado.
4. Benchmarks de CPU, memória, disco e GPU, com resultado salvo. Sempre com aviso antes.
5. Sobreposição em jogo.
6. Instalador.
