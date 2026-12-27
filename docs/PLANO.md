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

## Jogos: detecção, atalhos, sessões e sobreposição

Pedido em 27/12/2026. O núcleo de detecção, atalhos e gravação existe e pode ser testado no
terminal. Faltam as telas, a sobreposição, os perfis por jogo e salvar as escolhas do usuário.

Ainda sem teste real: gravação com um jogo aberto e atalhos com jogo em tela cheia.

### Detecção de apps e perfis

- Lista de apps e janelas abertos, com consumo por app: CPU, RAM e GPU. Disco ficou
  de fora: o contador do Windows por processo mistura disco com rede e outros. Consumo em watts por
  app não tem medição direta, então não entra. Rede por app: a investigar.
- É jogo: está na lista de jogos do próprio Windows (GameConfigStore) ou o usuário disse que é.
- Parece jogo: está em uma pasta da Steam (que também vende programas) ou usa Unity ou Unreal. A tela
  pergunta. Outras lojas entram pela lista do Windows; ler as bibliotecas delas fica para depois.
- O usuário pode adicionar um `.exe` na mão, e também dizer "isto não é jogo".
- Perfil por jogo: sobreposição, layout e gravação automática. Identificado pelo caminho do `.exe`.
- Só informações que o Windows dá sobre o processo. Nunca ler a memória do jogo nem injetar código.

### Atalhos

- Ações: mostrar/esconder a sobreposição, iniciar/parar a gravação, trocar o layout, marcar um
  momento, tirar print dos números. Todas podem ser trocadas ou desligadas.
- `RegisterHotKey` do Windows, com `MOD_NOREPEAT`. Não usar gancho de teclado.
- Conflito: entre as nossas ações, checado na tela; com outro programa, o Windows recusa o registro.
  Ele não diz qual programa é. Teclas usadas dentro do jogo não dá para detectar.
- Padrão: Ctrl + Alt + F7 a F11. Livres no PC de teste em 27/12/2026.
- Recusar F12 e combinações com a tecla Windows, que são reservadas.
- Testar com jogo em tela cheia e com jogo aberto como administrador.

### Gravação de sessão

- Início e fim por atalho ou por tempo fixo. Também para se o jogo fechar, e salva o que já tem.
- Guarda o tempo de cada quadro e, uma vez por segundo, uso, temperatura e clock de CPU e GPU.
  Sensor sem leitura fica vazio na sessão, nunca zero.
- Resultado: FPS médio (quadros ÷ tempo), 1% e 0,1% mais lentos, gráfico de tempo de quadro e marcas.
- 1% e 0,1% usam a mesma conta da tela ao vivo (média dos quadros mais demorados), só que na sessão
  inteira. O 0,1% precisa de pelo menos 1000 quadros; abaixo disso, mostra "sessão curta demais".
- Salva por jogo, no PC do usuário, com data, configuração do PC e uma anotação livre.
- Comparação de duas sessões do mesmo jogo, com a diferença em cada número. Avisar quando a duração
  for muito diferente ou o PC tiver mudado.
- "Quase igual" é menos de 3% de diferença. Número provisório: gravar o mesmo trecho de jogo umas 5
  vezes sem mudar nada e usar a variação encontrada.
- O FPS precisa de administrador, como hoje.

### Sobreposição

Requisito (27/12/2026): tem que aparecer também em tela cheia exclusiva. Proposta de dois
caminhos, em aberto. Nada implementado.

1. Janela nossa, transparente, sempre por cima e que deixa o clique passar. Sem injeção e sem
   instalar nada. Serve para jogo em janela, sem borda e "tela cheia" otimizada pelo Windows. Jogo em
   DirectX 12 deve cair aqui: o DirectX 12
   [não tem tela cheia exclusiva](https://learn.microsoft.com/windows/win32/direct3d12/swap-chains).
2. RTSS (RivaTuner Statistics Server) para tela cheia exclusiva de verdade, em DirectX antigo, OpenGL e
   Vulkan. O usuário instala o RTSS oficial; o Coolhead só escreve o texto na memória compartilhada
   dele. Quem entra no jogo é o RTSS, então o risco com anti-cheat existe: alguns jogos bloqueiam.

- O usuário liga o RTSS por jogo. Desligado por padrão em jogo com anti-cheat conhecido.
- Pelo RTSS o visual é texto e gráficos simples desenhados por ele, não o painel do app.
- Não distribuir o RTSS junto: é grátis, mas a permissão de redistribuir não foi confirmada.
- O arquivo do SDK com o formato da memória não traz licença. Escrever o nosso código a partir do
  formato, sem copiar o arquivo. O crate `rtss-sys` é MIT, mas parado desde 2023.
- Descobrir se o jogo está em tela cheia exclusiva: ver se o modo de exibição do PresentMon serve.
- Hook próprio: fora do plano. Muito trabalho e risco real de banimento, sem ganho sobre o RTSS.
- Widget da Game Bar: descartado. Exige um app UWP separado, não aceita WebView e a própria Microsoft
  [avisa](https://learn.microsoft.com/en-us/gaming/game-bar/known-issues) que ele pode não aparecer em tela cheia.
- Nenhum caminho garante compatibilidade com anti-cheat. Não prometer.
- Testar jogo a jogo, com e sem tela cheia exclusiva. Os atalhos e a gravação não dependem da
  sobreposição.
- Medir o custo em FPS com a sobreposição ligada e desligada.

## Etapas

1. Núcleo, terminal e janela provisória (feito).
2. FPS com PresentMon e temperatura da CPU (lendo a CPU; falta teste de FPS com jogo).
3. Telas do app: Início Simples e Avançado e temas (feito). Meu PC e Ajustes são provisórias; Testes e Histórico ainda não existem. Falta o desenho final dessas quatro.
4. Detecção de apps e jogos, consumo por app e perfis (núcleo feito, sem perfis e sem tela).
5. Atalhos e gravação de sessão, com histórico salvo, logs e comparação (núcleo feito, sem tela).
6. Sobreposição em jogo: janela nossa e, se aprovado, RTSS.
7. Benchmarks de CPU, memória, disco e GPU, com resultado salvo. Sempre com aviso antes.
8. Instalador.

As telas das etapas 4 a 7 dependem do desenho do app e de aprovação. O núcleo de cada uma pode ser feito antes.
