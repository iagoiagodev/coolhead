# Plano do Coolhead (nome de código: pcmon)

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
| FPS e tempo de quadro | Intel PresentMon (MIT) | Sim, ou grupo "Performance Log Users" | Liga como administrador; falta testar com jogo ao vivo |
| Temperatura e saúde dos discos | Windows Storage | Sim (negado sem admin no teste) | A fazer |
| CPU AMD Ryzen: temperatura e consumo | Driver de kernel (PawnIO) | Sim, para instalar e para ler | Lê (80 °C e 71 W no Ryzen 5 5600); falta comparar com o HWMonitor |
| CPU Intel: temperatura e consumo | Driver de kernel (PawnIO) | Sim, para instalar e para ler | A fazer |
| Placa-mãe: ventoinhas, tensões, temperaturas | Driver de kernel (PawnIO) | Sim, para instalar e para ler | Aprovado, a fazer |
| RAM: latências (CL, tRCD...) | Driver de kernel (PawnIO) | Sim, para instalar e para ler | A investigar |

Notas de medição:

- Uso de CPU é o tempo ocupado (`% Processor Time`), conferido contra `GetSystemTimes`.
  `% Processor Utility` mostrava valores bem maiores com o turbo ativo.
- FPS é do programa em primeiro plano; se o foco sai do jogo, continua no último enquanto ele
  desenhar. "1% mais lento" é a média do 1% de quadros mais demorados dos últimos 30 s, com pelo
  menos 100 quadros.
- Navegadores desenham por um processo separado da janela, então o FPS deles não aparece.
  Conferir também jogos da Microsoft Store, que podem ter o mesmo problema.
- A RTX 4060 não responde à leitura direta de consumo. Usamos a média das amostras do driver.

## PawnIO: prós e contras

Decisão em 27/12/2026: usar o PawnIO, se não houver opção melhor. O SDK de monitoramento
da AMD está fora: a licença mostrada na página da versão 2.10.1 só permite avaliação interna e
proíbe distribuir. O texto da versão 3.1.1 não foi conferido.

- A favor: assinado, usado pelo LibreHardwareMonitor no lugar do WinRing0, só executa
  módulos assinados.
- Contra: é um driver de kernel, precisa de admin para instalar, e o anti-cheat da FACEIT
  já bloqueou versões antigas (relatos de usuários; a 2.1.0 trocou a assinatura).
- Licença: o código do driver é GPL-2.0 com exceção para programas que falam com ele só por
  device IO control, e os módulos são LGPL-2.1. O instalador oficial pode ser redistribuído, mas
  o autor recomenda mandar o usuário baixar em pawnio.eu. Revisar tudo antes de distribuir.
- O driver só aceita SYSTEM e administradores, então o app precisa rodar como administrador para
  ler a CPU. Hoje ele abre sem isso e diz o que falta; decidir o padrão junto com o instalador.
- Sem ele, o app funciona e mostra "sem leitura" nesses campos.

WinRing0 e parecidos estão fora do projeto.

## Regras da tela Simples

- Médias dos últimos 10 s. Fôlego é 100% menos o maior uso entre CPU, GPU e memória.
- Atenção: fôlego abaixo de 20%. De 20% a 40%, está ok, mas sem convidar a abrir o jogo.
- Quente: a GPU chegou ao limite que ela mesma informa (na RTX 4060, 83 °C). Sem essa informação, 87 °C.
- A temperatura da CPU ainda não muda o estado: falta comparar com o HWMonitor.
- A curva da última hora fica só na memória e recomeça quando o app abre.

## Etapas

1. Núcleo, terminal e janela provisória (feito).
2. FPS com PresentMon e temperatura da CPU (lendo a CPU; falta teste de FPS com jogo), histórico e gravação de logs.
3. Telas do app: Início Simples e Avançado e temas (feito). Meu PC e Ajustes são provisórias; Testes e Histórico ainda não existem. Falta o desenho final dessas quatro.
4. Benchmarks de CPU, memória, disco e GPU, com resultado salvo. Sempre com aviso antes.
5. Sobreposição em jogo.
6. Instalador.
