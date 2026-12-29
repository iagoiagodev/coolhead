# Plano do Coolhead (nome de código: pcmon)

## Arquitetura

| Parte | Pasta | Função |
|---|---|---|
| Núcleo | `crates/pcmon-core` | Lê sensores e informações do PC. Não sabe nada de tela. |
| Terminal | `crates/pcmon-cli` | Protótipo e diagnóstico: `info`, `watch`, JSON e CSV. |
| Serviço dos sensores | `crates/pcmon-service` | `coolhead-sensores.exe`: lê a CPU, a placa-mãe, os discos e o FPS para o app abrir sem administrador. |
| Conexão com IA | `crates/pcmon-mcp` | `coolhead-mcp.exe`: a IA abre este programa, que repassa as perguntas ao app aberto. |
| Janela | `app` | Tauri 2 (Rust) com React e TypeScript. Segue o design aprovado. |

Tauri 2 estável, não a versão 3 (ainda alfa em dezembro de 2026).

Regra: sensor sem leitura é `None`/`null`, nunca zero nem estimativa escondida.

## Sensores

| Dado | Fonte | Precisa de admin? | Estado |
|---|---|---|---|
| CPU: uso e clock, total e por thread | Contadores do Windows (PDH) | Não | Funciona |
| RAM: usada, livre, total | Windows | Não | Funciona |
| GPU NVIDIA: uso, temperatura, clocks, VRAM, ventoinha (% e RPM) | NVML (vem com o driver NVIDIA) | Não | Funciona |
| GPU NVIDIA: consumo | Amostras da NVML | Não | Funciona |
| GPU AMD: uso, temperatura, clocks, VRAM, ventoinha (RPM), consumo | ADLX (vem com o driver AMD) | Não | Ainda não testado em hardware real |
| GPU Intel: uso, temperatura, clocks, VRAM, ventoinha, consumo | Level Zero Sysman (vem com o driver Intel) | O driver pode negar parte | Ainda não testado em hardware real |
| Qualquer GPU sem driver que responda: uso e VRAM | Contadores do Windows (PDH) e DXGI | Não | Conferido numa RTX 4060 |
| Discos: atividade, leitura, escrita | Contadores do Windows (PDH) | Não | Funciona |
| Rede: download e upload | Contadores do Windows (PDH) | Não | Funciona |
| CPU, placa-mãe, BIOS, pentes de RAM, discos | CPUID e WMI | Não | Funciona |
| FPS e tempo de quadro | Intel PresentMon (MIT) | Uma vez, para instalar o serviço | Igual ao ritmo do programa de teste em máquina virtual; falta testar com placa de vídeo e jogo ao vivo |
| Temperatura e saúde dos discos | `DeviceIoControl` do Windows, só leitura (NVMe e SATA) | Uma vez, para instalar o serviço | Conversão testada com dados de exemplo; falta comparar com outro programa |
| CPU AMD Ryzen: temperatura e consumo | Driver de kernel (PawnIO) | Uma vez, para instalar o serviço | Lê como administrador (80 °C e 71 W no Ryzen 5 5600); serviço instalado ainda sem teste; falta comparar com o HWMonitor |
| CPU Intel: temperatura, limite e consumo | Driver de kernel (PawnIO) | Uma vez, para instalar o serviço | Ainda não testado em hardware real |
| Placa-mãe: ventoinhas, temperaturas e 3,3 V | Driver de kernel (PawnIO) | Uma vez, para instalar o serviço | Ainda não testado em hardware real |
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

## Placas de vídeo

Código em `crates/pcmon-core/src/gpu/`. Só leitura: nenhuma função que muda a placa é chamada nem declarada por nome.

- A lista de placas vem do Windows (DXGI). O driver do fabricante completa; se ele falta, é antigo ou falha, ficam só o
  uso e a memória que o Windows informa. Valor fora do possível vira "sem leitura".
- As bibliotecas `amdadlx64.dll` e `ze_loader.dll` são abertas só da pasta do sistema e não vão no instalador.
- Principal: a escolhida em Meu PC (`placa.json`) ou, no automático, a dedicada com mais memória. Vem primeiro na lista, e é
  ela que o Início, o overlay e as gravações usam. Trocar de placa zera os mínimos e máximos dela.
- A tela esconde o sensor que nunca respondeu. O que respondeu e parou continua, sem número.
- Testes automáticos com placas de mentira: sem driver, driver antigo, falha, duas placas e valor absurdo. Nenhuma placa
  AMD ou Intel real foi lida.

| Caminho | Licença | Decisão |
|---|---|---|
| [ADLX](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX) | [MIT](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX/blob/main/LICENSE) desde dezembro de 2026 | Usado |
| [ADL](https://github.com/GPUOpen-LibrariesAndSDKs/display-library) | Contrato próprio da AMD | Não: a ADLX resolve |
| [Level Zero Sysman](https://oneapi-src.github.io/level-zero-spec/level-zero/latest/sysman/PROG.html) | [MIT](https://github.com/oneapi-src/level-zero/blob/master/LICENSE) | Usado |
| [IGCL](https://github.com/intel/drivers.gpu.control-library) | Contrato próprio da Intel | Não: não é licença aberta |

Outras fontes: [DXCore](https://learn.microsoft.com/windows/win32/dxcore/dxcore-adapter-property-types) (integrada ou não),
[NVML](https://docs.nvidia.com/deploy/nvml-api/) (`nvmlDeviceGetFanSpeedRPM`).

## Processador Intel

Código em `crates/pcmon-core/src/cpu_driver.rs`, com o módulo oficial `IntelMSR`, que só lê uma lista fechada de registradores.

- Só com o sensor do processador inteiro, que o próprio processador declara ("package thermal", no CPUID). Sem ele: modelo sem leitura.
- Temperatura: limite do processador (TjMax) menos a distância que o sensor informa. O limite só vale entre 60 e 125 °C.
- Consumo: diferença do contador de energia entre duas leituras. Contador parado ou valor impossível vira "sem leitura".
- Velocidade: a dos contadores do Windows, igual em AMD e Intel.
- Fontes: [manual da Intel, volume 4](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html)
  (`IA32_PACKAGE_THERM_STATUS`, `MSR_TEMPERATURE_TARGET`, `MSR_RAPL_POWER_UNIT`, `MSR_PKG_ENERGY_STATUS`) e
  [IntelMSR.p](https://github.com/namazso/PawnIO.Modules/blob/0.2.12/IntelMSR.p).

## Placa-mãe

Código em `crates/pcmon-core/src/super_io.rs` (o chip) e `board.rs` (o driver), com o módulo oficial `LpcIO`.

- Só chips Nuvoton e ITE reconhecidos pelo número. As tabelas vêm do
  [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (MPL-2.0), conferidas com a
  documentação do Linux para [Nuvoton](https://docs.kernel.org/hwmon/nct6775.html) e [ITE](https://docs.kernel.org/hwmon/it87.html).
- O chip exige escolher o que ler, então há escrita, mas só para isso: a senha de abrir e fechar a configuração, a parte
  do chip, o endereço e a página, que volta ao valor de antes. O chip de mentira dos testes reclama de qualquer outra.
- Fica como está o chip que a placa-mãe travou, desligou ou deixou em outra página. O LibreHardwareMonitor destrava; nós não.
- Outros programas de monitoramento: a trava `Global\Access_ISABUS.HTP.Method`, pedida nos comentários de
  [LpcIO.p](https://github.com/namazso/PawnIO.Modules/blob/0.2.12/LpcIO.p), protege cada leitura; o processador AMD usa
  `Global\Access_PCI`. Espera no máximo 50 ms e, se não conseguir, a leitura falta. A própria placa-mãe pode usar o chip sem
  essa trava.
- Nomes genéricos, porque a ligação muda em cada placa-mãe. Ventoinha só aparece depois de girar; parada depois disso é 0 RPM.
- Tensão: só 3,3 V e 3,3 V em espera, que têm o divisor dentro do chip. As outras têm divisor na placa-mãe e não aparecem.
- Notebook não é lido: quem cuida das ventoinhas é outro chip, que pode usar os mesmos endereços.
- Do serviço para o app: `\\.\pipe\CoolheadMais`, uma linha de JSON por segundo. Campo desconhecido é ignorado, então leitura
  nova não precisa de outro pipe.

### Conferir num PC real (precisa de administrador)

1. Abrir o Coolhead, aceitar o pedido do Windows e esperar 10 s em Avançado.
2. O grupo Placa-mãe mostra as ventoinhas que giram, entre 200 e 5000 RPM, e 3,3 V entre 3,1 e 3,5 V. Meu PC mostra o chip.
3. Comparar com o HWiNFO ou com a BIOS: diferença de até 10% no RPM e de 2 °C na temperatura parada.
4. Com o LibreHardwareMonitor aberto junto, os dois continuam lendo.
5. Fechar e abrir recusando a permissão: os mesmos números, agora pelo serviço.
6. Se aparecer um motivo no lugar dos números, anotar o texto e o modelo da placa-mãe.

## PawnIO: prós e contras

Decisão (27/12/2026): usar o PawnIO, se não houver opção melhor. O SDK de monitoramento
da AMD está fora: a licença mostrada na página da versão 2.10.1 só permite avaliação interna e
proíbe distribuir. O texto da versão 3.1.1 não foi conferido.

- A favor: assinado, usado pelo LibreHardwareMonitor no lugar do WinRing0, só executa
  módulos assinados.
- Contra: é um driver de kernel, precisa de admin para instalar, e o anti-cheat da FACEIT
  já bloqueou versões antigas (relatos de usuários; a 2.1.0 trocou a assinatura).
- Licença: o código do driver é GPL-2.0 com exceção para programas que falam com ele só por
  device IO control, e os módulos são LGPL-2.1. O instalador oficial pode ser redistribuído, mas
  o autor recomenda mandar o usuário baixar em pawnio.eu. Revisar tudo antes de distribuir.
- Sem ele, o app funciona e mostra "sem leitura" nesses campos.

WinRing0 e parecidos estão fora do projeto.

## Serviço dos sensores

Objetivo: abrir sem administrador e já mostrar temperaturas, discos e FPS. O Windows só entrega isso a
SYSTEM e administradores, então quem lê é um serviço. Vale para qualquer PC de 64 bits; o PawnIO só entra em AMD Ryzen e
em Intel que o Coolhead sabe ler.

- `coolhead-sensores ligar` copia o arquivo e o PresentMon para `Arquivos de Programas\Coolhead`, cria o serviço
  `CoolheadSensores` e inicia. O app faz isso ao abrir como administrador. `desligar` remove tudo.
- O app chama `ligar` pelo botão "Ligar leitura" (ou "Atualizar leitura", com um serviço antigo), só se a pessoa clicar.
- O serviço só envia números, por pipes locais: processador, placa-mãe, discos e quadros por processo. Não recebe comando
  nenhum e recusa outro computador. Sem app conectado, não lê nada.
- FPS: a própria conexão é o pedido. Com o primeiro app conectado o serviço abre o PresentMon, um só para todos, e
  encerra quando o último sai, quando o serviço para e quando ele cai.
- Discos: temperatura, vida usada e aviso de falha. Número de série nunca sai do serviço. Disco dormindo não é acordado.
- Inicia com o Windows. Se faltar, o app funciona sem essas leituras e diz o motivo.
- Versão: `SERVICE_VERSION` vai no comando do serviço. Só aumentar quando o serviço mudar de verdade, porque cada
  aumento troca o serviço na abertura como administrador; sem a permissão, mostra o convite. Um serviço antigo continua servindo o que já servia.
- Arquivos conferidos antes de instalar: o app leva o SHA-256 do serviço, e o serviço leva o do PresentMon e o do PawnIO.

## Regras da tela Simples

- Mostra a temperatura do processador e da placa de vídeo, cada uma com o próprio estado, pela média dos
  últimos 10 s. Uma sem leitura não esconde a outra.
- Quente: chegou ao limite da própria peça. Perto do limite: faltam 10 °C ou menos. Fora disso, normal.
- Limite da placa: o que ela mesma informa (na RTX 4060, 83 °C). Limite do processador: a temperatura
  máxima da lista de especificações da AMD, por modelo exato, em `crates/pcmon-core/src/cpu_limits.txt`.
  Sem limite conhecido, mostra só o número e "Limite desconhecido".
- Texto só com informação concreta: número, nome da peça, motivo ou o que fazer. Sem frase de efeito.
- "Na última hora" só com uma hora de leitura; antes, "desde que abriu".
- A curva da última hora em Início fica só na memória e recomeça quando o app abre.

## Histórico

- Uma leitura por minuto (média, menor e maior) de temperatura e uso da placa e do processador, e da memória. Fica em
  `historico`, na pasta de dados do app, um arquivo por dia, por 30 dias. Só guarda com o Coolhead aberto.
- Onde não houve leitura o gráfico deixa um buraco. Trocou de placa de vídeo: as leituras da antiga não entram na curva.
- Aviso: a média do minuto ficou a 10 °C ou menos do limite da peça. Uma queda de até 5 minutos não acaba o aviso.
  "Voltou a" aparece quando a peça fica 20 °C abaixo do limite. Sem limite conhecido, não há aviso.
- Exportar CSV: separado por ponto e vírgula e com vírgula decimal, como o Excel em português abre.

## Jogos: detecção, atalhos, sessões e sobreposição

Prontos no app: detecção, atalhos, gravação, histórico de partidas, a tela de uma gravação, a comparação entre duas, a
sobreposição, os programas abertos e os ajustes de cada jogo.

Ainda sem teste real: gravação com um jogo aberto, gravação que começa sozinha, aviso de calor, print dos números e
atalhos com jogo em tela cheia.

### Detecção de apps e perfis

- Lista de apps e janelas abertos, com consumo por app: CPU, RAM e GPU. Disco ficou
  de fora: o contador do Windows por processo mistura disco com rede e outros. Consumo em watts por
  app não tem medição direta, então não entra. Rede por app: a investigar.
- É jogo: está na lista de jogos do próprio Windows (GameConfigStore) ou o usuário disse que é.
- Parece jogo: está em uma pasta da Steam (que também vende programas) ou usa Unity ou Unreal. A tela
  pergunta. Outras lojas entram pela lista do Windows; ler as bibliotecas delas fica para depois.
- O usuário pode adicionar um `.exe` na mão, e também dizer "isto não é jogo".
- Perfil por jogo: sobreposição, gravação automática, tempo de cada gravação e aviso de calor. Identificado pelo
  caminho do `.exe`. O layout da sobreposição é um só para todos os jogos.
- "Não é um jogo" tira da lista e guarda as gravações.
- Só informações que o Windows dá sobre o processo. Nunca ler a memória do jogo nem injetar código.

### Atalhos

- Ações: mostrar/esconder a sobreposição, iniciar/parar a gravação, trocar o layout, marcar um
  momento, tirar print dos números. Todas podem ser trocadas ou desligadas.
- `RegisterHotKey` do Windows, com `MOD_NOREPEAT`. Não usar gancho de teclado.
- Conflito: entre as nossas ações, checado na tela; com outro programa, o Windows recusa o registro.
  Ele não diz qual programa é. Teclas usadas dentro do jogo não dá para detectar.
- Padrão: Ctrl + Alt + F5 a F11.
- "Só com um jogo aberto" solta as teclas fora do jogo, menos a de usar a sobreposição na janela em foco.
- O print guarda os números numa imagem em Imagens\Coolhead (`app/src-tauri/src/numbers.rs`), nunca a tela do jogo.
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
- O FPS vem do serviço dos sensores, sem abrir como administrador.
- Tela da gravação (`app/src-tauri/src/recording.rs`): curvas com até 356 pontos. No tempo de quadro fica o quadro mais
  lento de cada pedaço, para nenhum engasgo sumir. Trecho sem leitura é um buraco na curva, nunca zero.
- O CSV tem uma linha por quadro. Quem escolhe onde salvar é a pessoa.

### Sobreposição

Requisito: aparecer também em tela cheia exclusiva. O painel dentro do jogo é nosso, sem RTSS, e tem risco
de banimento em jogo on-line.

1. Janela nossa, transparente, sempre por cima e que deixa o clique passar. Sem injeção e sem
   instalar nada. Serve para jogo em janela, sem borda e "tela cheia" otimizada pelo Windows. É também para onde o
   overlay volta quando o de dentro do jogo não dá certo.
   Feita para a janela que a pessoa escolher em Ajustes > Overlay > Jogos, ou com Ctrl + Alt + F5
   (`app/src-tauri/src/floating.rs`). Vale até a janela fechar. Testada com uma janela própria: anda
   junto, some ao minimizar, fica atrás do que cobrir a janela e deixa o clique passar. Falta testar
   por cima de um jogo de verdade e a tecla.
2. Painel dentro do jogo, só para tela cheia exclusiva. EXPERIMENTAL. Código em `pcmon-overlay` (lado
   do Coolhead) e `pcmon-ingame` (a DLL). O DirectX 12 usa a `hudhook`, licença MIT, com MinHook, BSD de 2
   cláusulas. O DirectX 11 e o Vulkan são código nosso, este com as definições da `ash` (MIT ou Apache 2.0): no
   DirectX 11, a `hudhook` não refaz o desenho quando o jogo recria a placa, e o painel sumia. Os avisos de licença
   vão no instalador.

Estado do painel dentro do jogo:

- Testado num programa próprio de DirectX 11 (`crates/pcmon-ingame/tests/painel.rs`), em janela e em
  tela cheia exclusiva (1920x1080): o painel aparece, troca o texto e sai sem derrubar o programa.
- Testado num jogo de verdade, It Takes Two (DirectX 11, 64 bits, só no menu): apareceu sem borda e em
  exclusiva, trocou o texto e saiu, várias vezes, sem derrubar o jogo. Falta testar durante a partida.
- O Windows costuma trocar a exclusiva por "tela cheia otimizada". Para testar a de verdade, é preciso
  desligar as otimizações de tela inteira daquele jogo e desfazer depois. `D3DKMTCheckExclusiveOwnership`
  diz qual das duas está valendo; `GetFullscreenState` diz sim nas duas.
- Nesse jogo, a exclusiva só entrou quando a opção "Tela cheia" foi desfeita, com o menu já mostrando
  "Janela sem borda". Não sabemos por quê.
- Print comum em exclusiva devolve uma imagem velha. Use `print_tela`, nos exemplos de `pcmon-ingame`.
- Cinco estilos: Linha, Compacto e Só números (simples), Completo e Barra (avançados). Cada um guarda a
  própria lista de itens. No tamanho Médio, em 1920x1080, nenhum texto fica abaixo de 14 px.
- O Compacto mostra de fábrica FPS, média, 1% low, 0,1% low, tempo por quadro com gráfico, temperatura e uso de CPU e
  GPU, VRAM e RAM. Clock e watts vêm desligados. Quem tinha a lista antiga de fábrica passa para a nova uma vez só
  (`compact_renewed` no `overlay.json`); lista escolhida não muda, e o que for desligado depois não volta.
- O aplicativo empacotado foi testado no menu do It Takes Two: achou o jogo sozinho, mostrou os cinco
  estilos, mudou posição, tamanho, opacidade, cor e itens na hora, guardou as escolhas ao reabrir e saiu
  do jogo ao fechar. Mostrar/esconder, trocar de estilo e zerar pelo teclado funcionaram ali e no programa
  de teste em exclusiva de verdade. Para forçar a exclusiva no programa de teste sem mexer no registro,
  abra com `__COMPAT_LAYER=DISABLEDXMAXIMIZEDWINDOWEDMODE`.
- A prévia em Ajustes não mostra FPS: esses números só existem dentro do jogo.
- DirectX 11, DirectX 12 e Vulkan, de 64 bits. Faltam DirectX 9 e 10, OpenGL e 32 bits.
- A DLL espera o jogo mostrar quadros e escolhe pelo que viu: Vulkan, DirectX 12 e só então DirectX 11, porque um jogo
  pode carregar mais de um. Se nada aparecer em 15 s com o jogo na frente, sai e o overlay vai para cima da janela.
- Vulkan: desvia as funções que mostram o quadro e desenha com a placa e a fila do próprio jogo. Se houver outra camada
  entre o jogo e o nosso desvio, não desenha. Com a camada do FPS Monitor (`fpsmonvk64.dll`), nem entra: criar a segunda
  instância derruba o jogo, na hora ou ao fechar. O overlay fica na janela por cima. O desenho (`src/vulkan/overlay.wgsl`) já vai compilado em `overlay.spv`;
  quem mudar um gera o outro com a [naga](https://github.com/gfx-rs/wgpu/tree/trunk/naga) 27.
- Em HDR as cores do painel podem sair erradas: no DirectX 12 a DLL não tem como saber em que modo a tela está.
- Teste dos três: fluxo "Testar overlay", só com programas nossos (`crates/pcmon-ingame/examples`), numa máquina
  descartável com placa por software (WARP e lavapipe). Cobre aparecer e sair, redimensionar, tela cheia, recriar a
  tela, perder a placa, entrar duas vezes, queda do jogo e queda do Coolhead. Um dos trabalhos liga a camada de
  validação do Vulkan. **Falta ver numa placa de verdade e num jogo de verdade, em DirectX 12 e em Vulkan:**
  [passo a passo](TESTES-REAIS.md).
- Ligado ao aplicativo, em Ajustes: desligado por padrão, ativado por jogo, com aviso do risco de
  banimento sempre visível. A configuração fica em `overlay.json`, na pasta de dados do app.
- FPS, média, 1% e 0,1% low são medidos pela DLL, sem administrador, desde que o jogo abriu ou desde a
  última vez que foram zerados. O 1% aparece com 100 quadros e o 0,1% com 1000.
- Recusa se achar anti-cheat no jogo, nas pastas dele ou ativo no PC. Não há como forçar, nem em
  teste. Não esconder o painel do anti-cheat nem tentar contornar.
- A lista não é completa. Jogo on-line fora dela ainda pode banir.
- A DLL mede o tempo dos quadros e desenha o que o Coolhead manda. Não lê nada do jogo. Sai sozinha quando o Coolhead fecha ou fica 5 s sem responder.
- Com o jogo aberto, o Windows segura o arquivo da DLL. Uma atualização do app precisa esperar ela sair.
- Descobrir se o jogo está em tela cheia exclusiva: usar `D3DKMTCheckExclusiveOwnership`.

Meta: chegar ao nível do FPS Monitor, que desenha dentro do jogo com motor próprio. Ordem do nosso painel:

1. DirectX 11 no programa de teste, depois num jogo offline sem anti-cheat. Antes do primeiro jogo,
   explicar a quem testa como funciona e o risco.
2. DirectX 12 e Vulkan nos programas de teste (feito), depois num jogo offline sem anti-cheat.
3. DirectX 9, OpenGL e jogos de 32 bits.

O fabricante do FPS Monitor diz ser compatível com alguns anti-cheats. Isso não vale para o nosso:
com anti-cheat, o painel de dentro continua recusando e fica só a janela por cima.
- Widget da Game Bar: descartado. Exige um app UWP separado, não aceita WebView e a própria Microsoft
  [avisa](https://learn.microsoft.com/en-us/gaming/game-bar/known-issues) que ele pode não aparecer em tela cheia.
- Nenhum caminho garante compatibilidade com anti-cheat. Não prometer.
- Testar jogo a jogo, com e sem tela cheia exclusiva. Os atalhos e a gravação não dependem da
  sobreposição.
- Medir o custo em FPS com a sobreposição ligada e desligada.

## Otimizações do Windows

Feito na 0.3.0: a aba Otimizações com quatro ajustes do usuário, ponto de restauração, registro em disco e Desfazer. Na
0.5.0: mais cinco ajustes, Inicialização e Limpeza. Na 0.7.0: mais cinco ajustes no lugar dos botões que só abriam as
Configurações, escolha em vários grupos aplicada de uma vez e prévia do antes e depois.
O código fica em `crates/pcmon-tweaks`.

| Ajuste | Onde fica | Fonte |
|---|---|---|
| Modo de Jogo | `HKCU\Software\Microsoft\GameBar`, `AutoGameModeEnabled` | [Configurações do Windows 11](https://learn.microsoft.com/windows/apps/develop/settings/settings-windows-11) |
| Gravação em segundo plano | Função `AppCaptureManager` | [AppCaptureManager](https://learn.microsoft.com/uwp/api/windows.media.capture.appcapturemanager) |
| Aceleração do mouse | Função `SystemParametersInfo`, `SPI_SETMOUSE` | [SystemParametersInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow) |
| Otimizar jogos em janela | `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`, `SwapEffectUpgradeEnable` | [A opção é documentada](https://support.microsoft.com/en-us/topic/3f006843-2c7e-4ed0-9a5e-f9389e535952); o lugar no registro, não |
| Recomendações no menu Iniciar | `HKCU\...\Explorer\Advanced`, `Start_IrisRecommendations` (Windows 11 22H2) | [Configurações do Windows 11](https://learn.microsoft.com/windows/apps/develop/settings/settings-windows-11) |
| Final do nome dos arquivos | `HKCU\...\Explorer\Advanced`, `HideFileExt` | [Configurações do Windows 11](https://learn.microsoft.com/windows/apps/develop/settings/settings-windows-11) |
| Finalizar tarefa na barra | `HKCU\...\Explorer\Advanced\TaskbarDeveloperSettings`, `TaskbarEndTask` (Windows 11 23H2) | [WindowsDeveloperConfig](https://github.com/microsoft/WindowsDeveloperConfig) |
| Animações do Windows | Função `SystemParametersInfo`, `SPI_SETCLIENTAREAANIMATION` | [SystemParametersInfo](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow) |
| Preferir IPv4 | `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters`, `DisabledComponents`, bit `0x20` | [Configurar o IPv6](https://learn.microsoft.com/troubleshoot/windows-server/networking/configure-ipv6-in-windows) |
| Atualizações para outros PCs | `HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization`, `DODownloadMode` 0 | [DODownloadMode](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-deliveryoptimization#dodownloadmode) |
| Dados de diagnóstico | `HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection`, `AllowTelemetry` 1 | [AllowTelemetry](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-system#allowtelemetry) |
| Histórico de atividades | `HKLM\SOFTWARE\Policies\Microsoft\Windows\System`, `PublishUserActivities` 0 | [PublishUserActivities](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-privacy#publishuseractivities) |
| Localização | `HKLM\SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors`, `DisableLocation` 1 | [AllowLocation](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-system#allowlocation) |
| Código de anúncios | `HKLM\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo`, `DisabledByGroupPolicy` 1 | [DisableAdvertisingId](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-privacy#disableadvertisingid) |

- Quem muda os ajustes do usuário é o app. O `coolhead-ajustes` cria o ponto de restauração e muda os do PC inteiro: IPv4
  e as cinco políticas, num pedido só para o lote.
- Queda no meio: na próxima abertura, o app volta sozinho o que ficou pela metade. Os do PC inteiro esperam a pessoa:
  aparecem como ligados, com Desfazer.
- Política trava a opção igual nas Configurações, com o aviso de que ela é gerenciada pela organização. O texto do ajuste
  diz isso, e Desfazer destrava.
- Windows Home: a Microsoft só lista Pro, Enterprise, Education e IoT para essas políticas. A de entrega de atualizações
  foi vista valendo num Home. O efeito das outras no Home ainda não foi provado.
- Entrega de atualizações: o 0 só tira o compartilhamento entre PCs. As atualizações continuam vindo da Microsoft.
- "Marcar recomendados" não marca nada do Avançado nem o que tira algo da pessoa: gravação e localização.
- "Ver antes e depois" usa o valor lido do PC e não muda nada. O que aparece na tela tem desenho nosso; o resto, palavras.
- Ao desinstalar, uma janela lista os ajustes que ficaram e oferece desfazer. Só mexe no que ainda está como o Coolhead
  deixou.
- Limite de energia e teto de clock da placa: ligados desde a 0.14.0. O `coolhead-ajustes` passou no
  [teste numa RTX 4060](TESTES-REAIS.md#limite-de-energia-e-teto-de-clock): aplicou, a placa obedeceu em 1 s, e Desfazer
  devolveu os valores de fábrica. Só com uma placa NVIDIA no PC; sem ela, com mais de uma ou sem suporte, a tela explica
  o motivo e não oferece.
  - Depois de reiniciar, a placa volta ao de fábrica, e o Coolhead mostra o que lê dela. A energia dá para ler sempre.
  - O driver não informa o teto em uso. O Coolhead anota o valor numa chave que o Windows apaga ao reiniciar. Dormir, ou
    Desligar com a inicialização rápida, não apaga a chave: se o registro do Windows mostrar que isso aconteceu depois de
    aplicar, ou se a placa passar do teto, a tela diz "Pode não valer mais" e mantém o Desfazer.
- Clock a mais e ventoinha da placa NVIDIA: prontos, mas desligados na opção de compilação `placa-vigia`.
  Sem ela, a tela esconde e o `coolhead-ajustes` recusa. Os dois passaram numa RTX 4060, direto no
  `coolhead-ajustes`. Falta a rodada pela tela, com jogo, suspender e desligar: o roteiro está em
  [Testes numa placa de verdade](TESTES-REAIS.md). Como funciona:
  - Só pela [NVML](https://github.com/NVIDIA/go-nvml/blob/main/gen/nvml/nvml.h), a biblioteca oficial da NVIDIA:
    `nvmlDeviceSetClockOffsets`, `nvmlDeviceSetFanSpeed_v2` e `nvmlDeviceSetDefaultFanSpeed_v2`. Só com uma placa no PC.
  - Limites nossos, bem menores que os do driver: clock de +15 a +90 MHz, de 15 em 15 (sugerido 45), e ventoinha de 40 a
    100%, de 5 em 5 (sugerido 60). Os números são uma escolha cautelosa, não uma garantia da NVIDIA.
  - O clock sobe um passo por vez. Teste de 15 s com a placa de fábrica, 30 s em cada passo e 60 s no último. O teste
    desenha a mesma cena várias vezes e compara as imagens: um ponto diferente já reprova. Roda em outro processo, para
    uma placa travada não levar o vigia junto. No total, até uns 4 minutos, com "Parar o teste".
  - O `coolhead-ajustes` continua aberto como vigia e olha tudo a cada meio segundo. Volta ao de fábrica se o app fechar
    ou cair, se a placa ficar três leituras seguidas a 3 °C do alvo dela, ou sem leitura, se o driver registrar falha no
    Windows e se o PC dormir. Se outro programa mudar a placa, o Coolhead larga o ajuste e deixa o valor do outro.
    O limite de calor é o que a placa informa: na RTX 4060, 83 °C, e o corte fica em 80 °C. Um teste com a placa já quente
    pode parar antes do fim. O corte não sobe por causa disso.
  - A ventoinha acelera aos poucos: numa RTX 4060, foi de 33% a 60% em uns 12 s. Por isso, quem diz se o ajuste ainda é
    do Coolhead é o controle manual e a velocidade **pedida**, lida com `nvmlDeviceGetTargetFanSpeed`
    ([NVML](https://github.com/NVIDIA/go-nvml/blob/main/gen/nvml/nvml.h)), em todas as ventoinhas. Se a placa não informa a
    velocidade pedida, o Coolhead não oferece o ajuste. Aceita 1% de diferença, porque a placa pode
    arredondar. Se outro programa muda só uma ventoinha, as outras voltam para a automática.
  - Ventoinha travada não é detectada: a própria NVIDIA avisa que a leitura não mostra isso. Quem protege é o corte de calor.
  - Se outro programa já mexe no clock ou na ventoinha, recusa antes de começar.
  - A anotação fica numa chave do registro que o Windows apaga ao reiniciar. Assim o app sabe, na abertura seguinte, que
    o PC reiniciou no meio, e conta isso no histórico. O ajuste nunca volta sozinho.
  - Limite conhecido: se alguém encerrar o vigia à força, ninguém devolve a placa. O app continua mostrando o ajuste, com
    Desfazer, que pede administrador. Por isso o mínimo da ventoinha é 40%, e não os 30% que a placa aceita.
  - Falta ver numa conta comum, em que o sim vem de outra conta: o vigia pode não conseguir falar com o app. Nesse caso,
    ele recusa antes de mexer.
  - O teste não prova que todo jogo vai ficar estável. A tela diz isso.
  - Memória de vídeo ficou de fora: ela pode corrigir erros em silêncio, e a imagem certa não provaria nada. O que falta
    estudar está em [Mais FPS](#mais-fps).
- Inicialização: usa a mesma chave do Gerenciador de Tarefas (`Explorer\StartupApproved`), que não tem documentação da
  Microsoft. Os de todas as contas passam pelo `coolhead-ajustes`, com confirmação. O valor de antes fica guardado, mas
  não cria ponto de restauração.
- Limpeza: só `%LocalAppData%\Temp` e os relatórios de erro da conta, parados há mais de 7 dias. Um item só sai inteiro.
  Atalho, junção, arquivo em uso ou que mudou depois da lista ficam onde estão.

0.6.0: Modo Jogo e Testar antes e depois.

- Modo Jogo: prioridade alta, plano de alto desempenho (só na tomada) e programas escolhidos fechados com o pedido
  normal. O estado anterior vai para o disco antes de cada mudança; ao fechar o jogo, o Coolhead ou na próxima abertura,
  tudo volta. Se o jogo recusar a prioridade, avisa e não insiste. Não pausa programas.
- Notificações: só um botão para a tela do Windows. Liberar memória ficou de fora: pede administrador e não provou efeito.
- Testar FPS no jogo (chamava Testar antes e depois até a 0.7.1): três gravações de cada lado. Só mostra diferença quando
  os dois grupos não se misturam.

Ficou de fora, e por quê:

| Ajuste | Motivo |
|---|---|
| Serviços sob demanda, índice da busca | Sem orientação oficial da Microsoft para PC de casa |
| Fila da placa de vídeo (HAGS) e placa dedicada | A Microsoft só documenta a tela das Configurações, não o valor no registro. A placa dedicada ainda é por programa |
| Widgets | O Windows 11 recusa a gravação da política `AllowNewsAndInterests` até de um administrador (visto na versão 26200), e `TaskbarDa` também é protegido. Não contornar |
| Apps promovidos, busca do Bing, apps da Loja em segundo plano, funções de IA | A regra não vale no Windows Home |
| Extras do Edge | Regra de empresa: o Edge passa a dizer que é gerenciado |
| Plano "Desempenho Máximo", otimização de tela cheia por jogo, pacotes pequenos (Nagle) | Sem fonte oficial que garanta |
| Teredo | O Windows já deixa desligado |
| Hibernação | Não dá para provar o Desfazer nas máquinas de teste |
| Miniaturas, cache da placa, Lixeira e `C:\Windows\Temp` | Não são só temporários parados há 7 dias, ou pedem administrador |

Regras:

- Dois níveis, Recomendado e Avançado. Nada vem marcado. Cada ajuste diz o que faz e o risco.
- Fora: Defender, Windows Update, firewall e qualquer proteção do Windows.
- Não prometer mais FPS. O app oferece medir antes e depois e mostra só o que mediu.

Como aplica:

1. Lê o valor atual. Se já estiver assim, diz isso e não mexe.
2. Mostra a lista do que vai mudar e pede confirmação.
3. Cria um ponto de restauração e confere se ele existe. O Windows pode pular a criação quando há um recente.
   Sem ponto confirmado, não muda nada.
4. Grava no disco o valor de antes, inclusive "não existia", e só então muda. Depois lê de novo para conferir.
5. "Desfazer" volta ao valor gravado. Se outro programa mudou depois, avisa antes de voltar.

Permissão: ajuste que vale para o PC todo precisa de administrador. Um programa separado, `coolhead-ajustes`, abre
só na hora, com o pedido do Windows, faz os ajustes confirmados e fecha. Ele aceita só ajustes da nossa lista, nunca
uma chave ou um comando livre. O serviço dos sensores continua sem receber comando.

Fontes:

- [WinUtil](https://github.com/ChrisTitusTech/winutil/blob/main/LICENSE): não copiar
  código. As chaves e políticas do Windows são fatos documentados, e o código que mexe nelas é nosso. Sem crédito na
  tela. Se um trecho for copiado, a licença MIT exige o aviso no arquivo de licenças de terceiros.
- O&O ShutUp10++: programa fechado. Não embutir nem copiar. Os ajustes de privacidade saem da documentação da Microsoft.
- Cada ajuste entra só com fonte oficial e teste de aplicar e desfazer. Conferir quais não valem no Windows Home.

Ordem: ler o estado sem mudar nada; aplicar e desfazer poucos ajustes do usuário, sem administrador; os que pedem
administrador; por fim Modo Jogo, inicialização e limpeza. Testar primeiro em máquina virtual.

### Modo Jogo

Liga quando um programa marcado como jogo abre e desfaz tudo quando ele fecha.

- Prioridade alta para o jogo, nunca "tempo real". Se o anti-cheat recusar, avisa e não insiste.
  Recusa é [comum em jogo protegido](https://bitsum.com/apps/process-lasso/docs/help/anti-cheat/). Não usar o
  desvio de gravar a prioridade no registro do Windows.
- Plano de energia de alto desempenho enquanto o jogo estiver aberto. Avisar que esquenta e gasta mais.
- Programas de fundo escolhidos pela pessoa: fecha com o pedido normal, nunca à força, e reabre depois.
- Pausar programas: recomendado tirar. A função do Windows é
  [feita para depuradores](https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-suspendthread)
  e pode travar quem espera pelo programa pausado. A alternativa é o modo de eficiência do Windows.
- Segurar notificações: o Coolhead não liga isso sozinho, porque a função
  [exige liberação da Microsoft](https://learn.microsoft.com/uwp/api/windows.ui.shell.focussessionmanager). O Windows 11 já tem
  ["Não incomodar" automático ao jogar](https://support.microsoft.com/windows/8942c744-6198-fe56-4639-34320cf9444e): pôr um botão
  que abre essa configuração.
- Nunca mexe em programa do Windows, antivírus, anti-cheat ou driver.
- Memória em espera: desligado por padrão, só com menos de 1 GB livre. O Windows já libera essa memória quando
  precisa, então só fica se o teste mostrar diferença. Precisa de administrador.
- Guarda o estado anterior no disco. Se o PC ou o Coolhead cair, desfaz na próxima abertura.

### Outros ajustes para jogos

| Ajuste | Decisão |
|---|---|
| Gravação em segundo plano (Game DVR) | Recomendado |
| Programas que abrem com o Windows | Tela própria; desligar não desinstala |
| Arquivos temporários | Tela própria; só os sem uso há mais de 7 dias, com lista e confirmação. Não dá para desfazer |
| HAGS e otimização de tela cheia | Fora: sem fonte oficial do valor. O efeito muda de PC para PC e tela cheia é por jogo |
| Rede | Avançado, com explicação do que cada um muda |
| Resolução do timer | Fora: desde o Windows 10 2004 o pedido [não muda mais o sistema todo](https://learn.microsoft.com/windows/win32/api/timeapi/nf-timeapi-timebeginperiod), então não chegaria ao jogo |
| Proteções de segurança da CPU e serviços críticos | Fora, também no Avançado |

### Medir antes e depois

- Três gravações de 1 minuto de cada jeito, no mesmo trecho do jogo, com a gravação de sessão do Coolhead.
- Só mostra diferença quando todas as de um lado ficam acima ou abaixo de todas as do outro. Senão, "Sem diferença".
- Com três de cada lado, o acaso sozinho separa os lados em 1 de cada 10 comparações (2 em 20). Dizer "diferença
  medida", sem tratar como certeza, e oferecer repetir.
- Depende da gravação testada com jogo de verdade (etapa 5). Vale só para aquele jogo e aquele PC.

## Testes e ajustes com IA: o que dá para fazer

Os testes e o histórico estão no app (`crates/pcmon-bench` e a aba Testes), e a IA propõe planos com os ajustes do Windows.
Os ajustes da placa não entram em planos: energia e teto a pessoa escolhe na tela, e o clock a mais e a ventoinha estão
desligados. Os limites da placa abaixo foram lidos numa RTX 4060 com driver 621.47. O limite de energia e o teto de clock
foram mudados e devolvidos com o `nvidia-smi` e com o Coolhead.

Ordem:

1. Testes e histórico (feito).
2. Conectar IA só para ler e para pedir um teste, com confirmação (feito; falta a conversa real com cada IA).
3. Plano de ajustes proposto pela IA e aplicado pela pessoa (feito, só com os ajustes do Windows).
4. Aplicar e desfazer na placa: primeiro baixar o limite de energia e pôr teto de clock (feito; a IA não
   propõe).
5. Clock a mais, com teste de estabilidade em cada passo (código pronto e desligado; passou nos primeiros testes numa
   RTX 4060, faltam suspender, desligar, jogo e a tela).
6. Ventoinha, com o processo separado que vigia o app (código pronto e desligado; passou nos primeiros testes, falta o
   mesmo que no 5).
7. Curve Optimizer: avaliado, não entra. Ver [a conclusão](#curve-optimizer-avaliação).

Fora: overclock agressivo, voltagem acima da fábrica, BIOS, PBO, curva de voltagem da placa e promessa de mais FPS.

Confirmação: uma só para o plano inteiro. Ela mostra, de cada ajuste, o valor atual, o máximo e o tamanho do passo, e nada
fora da lista muda. O plano espera a resposta da pessoa por 10 minutos; depois disso, é recusado.

| Ajuste | Dá pelo Windows? | Faixa lida | Some ao reiniciar? |
|---|---|---|---|
| Placa: limite de energia | Sim, NVML, com administrador | 90 a 115 W; o padrão já é o máximo, só dá para baixar | Sim, documentado |
| Placa: teto de clock | Sim, NVML, com administrador | Até 3105 MHz | Sim, documentado |
| Placa: deslocamento de clock | Sim, NVML, com administrador | Núcleo -1000 a +1000 MHz; memória -2000 a +6000 MHz | Não documentado, testar |
| Placa: ventoinha | Sim, NVML; conferir se pede administrador | 30 a 100 %, um controle só | Não documentado, testar |
| Placa: curva de voltagem | Fora: sem função pública encontrada na NVML nem na NVAPI | | |
| Ryzen 5 5600: Curve Optimizer | Não de forma segura | Sem documentação da AMD para programas | Relato em 5800X3D: sim, e também ao suspender |

- A faixa que o driver aceita não é faixa segura. O Coolhead usa limites próprios, bem menores.
- Menos voltagem na placa só de forma indireta: subir um pouco o clock, pôr um teto e baixar o limite de energia.
- Ventoinha manual: a NVIDIA avisa que o programa passa a responder pela temperatura e que velocidade baixa demais pode
  queimar a placa. Se o Coolhead travar, alguém precisa voltar para Automático: isso fica no `coolhead-ajustes`, um
  processo separado que vigia o app.
- O serviço dos sensores continua sem receber comando. Quem muda é o `coolhead-ajustes`, só com valores da nossa lista.
- Gravar em disco o valor anterior antes de cada mudança, e conferir os valores ao abrir e ao voltar da suspensão.
- Limite de temperatura: placa, o alvo que ela informa (83 °C na RTX 4060; ela reduz o clock por calor aos 95 °C e desliga aos 100 °C).
  Processador, o valor de `cpu_limits.txt`. O teste para antes, com folga.

Testes:

- Pontos e medidas só valem dentro do Coolhead. Cada resultado guarda a versão do teste, e versões diferentes não são
  comparadas. Quem mudar a conta de um teste sobe a versão dele.
- Diferença abaixo de 3% (15% no disco) aparece como "Sem diferença": pode ser só o acaso de um teste para o outro. Os 3%
  são uma escolha; falta medir repetindo os testes no mesmo PC.
- Para sozinho quando a peça passa três leituras seguidas no limite dela: na placa, o alvo que ela informa; no processador,
  o valor de `cpu_limits.txt`. Teste interrompido não salva nada. Sem a temperatura do processador, a tela avisa antes de
  começar que a parada por calor não funciona nele.
- Em aberto: há peça feita para trabalhar no limite, como os Ryzen 7000 a 95 °C e placas que seguram a temperatura alvo.
  Nelas, essa regra para um teste que estava normal. Decidir antes de publicar.
- Cena 3D: desenhada fora da tela em 1920x1080, sem prévia, com D3D11.
- Memória: leitura com todos os núcleos e acesso aleatório num bloco maior que o cache.
- Disco: só o disco onde o Coolhead guarda os dados, sem o cache do Windows. Vale a melhor volta, e o teste lê e grava
  pouco: em leitura contínua, um SSD NV2 caiu de 3.700 para 1.400 MB/s em segundos. Depois de
  vários testes seguidos, ele levou mais de 3 minutos para se recuperar. Repetir logo em seguida dá um número menor.
- Temperatura do disco: vem do serviço dos sensores, porque o Windows nega sem administrador.

Fontes: [NVML](https://github.com/NVIDIA/go-nvml/blob/main/gen/nvml/nvml.h),
[RyzenSMU](https://github.com/namazso/PawnIO.Modules/blob/main/RyzenSMU.p),
[ZenStates-Core](https://github.com/irusanov/ZenStates-Core),
[relato sobre o 5800X3D](https://github.com/PrimeO7/How-to-undervolt-AMD-RYZEN-5800X3D-Guide-with-PBO2-Tuner),
[NVIDIA sobre voltagem](https://forums.developer.nvidia.com/t/documentation-on-voltage-control-in-nvml/290980).

## Curve Optimizer: avaliação

É o ajuste da AMD que baixa um pouco a voltagem de cada núcleo do Ryzen. **Conclusão: não dá para fazer com segurança pelo
Coolhead hoje. Não vai entrar, e nada disso foi escrito no código.** Por quê:

1. **Não há caminho oficial.** O [kit da AMD para programas](https://www.amd.com/en/developer/ryzen-master-monitoring-sdk.html)
   é apresentado como de monitoramento, e não achamos nele uma função pública que mude isso.
2. **O caminho que existe não é documentado.** O módulo
   [RyzenSMU](https://github.com/namazso/PawnIO.Modules/blob/main/RyzenSMU.p) do PawnIO, assinado, repassa comandos de 0
   a 255 ao processador sem dizer o que cada um faz. O número certo muda com a família do processador, e um errado pode
   mexer em outra coisa.
3. **Licença.** O projeto público que conhece os comandos, o [ZenStates-Core](https://github.com/irusanov/ZenStates-Core), é
   GPL-3.0. O Coolhead não pode copiar dele.
4. **Um teste curto não prova que ficou estável.** Pouca voltagem pode falhar com o PC quase parado, dias depois, e
   corromper arquivos antes de travar. Na placa de vídeo dá para comparar a imagem e voltar; aqui, o erro
   pode derrubar o próprio programa que deveria voltar.
5. **Garantia.** O Curve Optimizer faz parte do PBO, que, [segundo a AnandTech](https://www.anandtech.com/show/16267),
   tira a garantia. Não achamos o texto da própria AMD para conferir.

A favor: pelo [relato num 5800X3D](https://github.com/PrimeO7/How-to-undervolt-AMD-RYZEN-5800X3D-Guide-with-PBO2-Tuner), o
ajuste feito com o Windows aberto some ao reiniciar. Isso ajuda a sair de um valor ruim, mas não evita arquivo corrompido.

Quem quiser usar tem a ferramenta da própria AMD, o Ryzen Master, que
[faz isso em computadores de mesa com Ryzen 5000](https://www.amd.com/content/dam/amd/en/documents/products/software-tools/faq-curve-optimizer.pdf),
ou a BIOS. O risco e a garantia são os mesmos. Reavaliar só se a AMD publicar a função ou a documentação dos comandos.

## Mais FPS

O foco é FPS, não economia: o limite de energia e o teto de clock continuam na tela, mas não ajudam
nisso. Nenhum número abaixo é promessa. Cada ganho é medido com o Testar FPS no jogo, e "Sem diferença" é uma resposta
válida.

**Pronto na 0.15.0:**

- O resultado do Testar FPS no jogo é um recibo: o que mudou, com o valor de antes e o de depois, e só o que foi medido
  (FPS médio, 1% e 0,1% mais lentos, temperatura e consumo da placa). O botão de desligar fica na mesma tela. Se o valor
  do ajuste mudar no meio, o teste é recusado, para não misturar duas coisas.
- O limite de energia e o teto de clock da placa também podem ser testados assim.
- Quem segura o FPS: com a placa em 95% ou mais nas seis gravações, a tela diz que é ela. Com 85% ou menos em todas, diz
  que sobrou placa. No meio disso, não diz nada. As duas faixas são escolha nossa.
- Modo Jogo: os programas de fundo que mais usaram o processador, só com o jogo na frente. A lista não fecha nada sozinha.
- Meu PC: aviso de memória RAM abaixo do que o pente anuncia. O Coolhead não mexe na BIOS.

**Placa de vídeo: é onde há mais a ganhar.** O limite de energia da RTX 4060 testada já vem no máximo (115 W).

1. **Clock a mais.** Pronto e desligado. Primeiro, a [rodada final pela tela](TESTES-REAIS.md); depois, liberar. A faixa
   continua de 15 a 90 MHz, com teste a cada passo. Num teste, +100 MHz e mais energia deram
   [2% num jogo](https://www.tomshardware.com/news/to-no-ones-surprise-the-rtx-4060-is-an-unimpressive-overclocker).
2. **Clock da memória de vídeo: estudo.** O app não usa e não oferece. O caminho é `nvmlDeviceSetClockOffsets` com o tipo
   memória ([NVML](https://github.com/NVIDIA/go-nvml/blob/main/gen/nvml/nvml.h)), e pede administrador. Um guia que levou
   núcleo, memória e a curva de voltagem ao extremo teve de
   [6,5% a 10% em três jogos](https://en.overclocking.com/tweak-league-tutorial-overclock-your-rtx-4060-and-get-10-fps/),
   e avisa que esse ajuste perde estabilidade. Aqui a faixa será bem menor, e o ganho também.
   - Pronto: um teste (`crates/pcmon-bench/src/vram.rs`) que grava e confere metade da memória livre, até 4 GB, conta os
     bits errados e mede a velocidade. Não muda ajuste nenhum. A regra para um passo ficar: nenhum erro e no máximo 2%
     mais lento que o anterior. Ficar mais lento pode ser a memória repetindo leituras com erro. O
     [Notebookcheck](https://www.notebookcheck.net/Nvidia-GeForce-RTX-5090-departs-from-RTX-3090-Ti-and-RTX-4090-flagship-tradition-drops-VRAM-ECC-for-pro-workloads.958141.0.html)
     diz que a GDDR6 faz isso. Não achamos um texto da NVIDIA sobre a RTX 4060.
   - Falta saber quanto o clock lido sobe para cada MHz pedido. Num
     [fórum da NVIDIA](https://forums.developer.nvidia.com/t/nvmldevicegetminmaxclockofpstate-nvmldevicesetclockoffsets-issues/318332),
     um usuário manda o dobro do valor, e ninguém da empresa explica. Só medindo na placa.
   - Falta definir a faixa curta e o passo, e testar a memória sozinha antes de juntar com o clock.
   - A RTX 4060 testada não informa a temperatura da memória. O corte por calor usaria só a do chip, e a tela diria isso.
3. **Ventoinha.** Não dá FPS sozinha. Ajuda se o calor estiver segurando o clock.

**Processador: num Ryzen 5 5600, o ganho seguro e sem BIOS é pequeno ou nenhum.** O processador já sobe o clock sozinho.

| Caminho | Ganho | Decisão |
|---|---|---|
| Prioridade do jogo, plano de energia e fechar programas pesados (Modo Jogo) | Pode ajudar quando outro programa disputa o processador. Sem isso, espere pouco ou nada | Feito, com a lista de quem mais usa o processador durante o jogo |
| PBO, que deixa o processador passar do limite de fábrica | [2% em jogos num 5600](https://www.techpowerup.com/review/amd-ryzen-5-5600/22.html), com uma RTX 3080 | Fora. A [AMD diz](https://www.amd.com/en/products/software/ryzen-master.html) que o uso tira a garantia |
| Clock fixo em todos os núcleos | O mesmo teste chegou a 4,6 GHz, contra 4,4 GHz de fábrica, gastando bem mais | Fora: mexe na voltagem |
| Curve Optimizer | Não medido por nós | Fora. Ver [a avaliação](#curve-optimizer-avaliação) |
| Memória RAM abaixo da velocidade do kit | Muda de PC para PC | Feito: só avisa. Corrigir é na BIOS, com a pessoa |
| Desligar a Integridade da memória do Windows | [Uns 3% num Ryzen 7 5800X](https://www.tomshardware.com/news/windows-11-gaming-benchmarks-performance-vbs-hvci-security) | Fora: é proteção do Windows |

**Velocidade da RAM.** O Windows informa a velocidade em uso e a que o pente declara
([Win32_PhysicalMemory](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-physicalmemory),
[SMBIOS 3.7, tipo 17](https://www.dmtf.org/sites/default/files/standards/documents/DSP0134_3.7.0.pdf)). Um pente com XMP ou
EXPO pode declarar só a velocidade básica. Por isso também lemos o código da peça da G.Skill, que
[traz a velocidade](https://www.gskill.com/faq). Corsair, Kingston e outras: só o que o pente declara, então pode faltar
aviso.

Ordem: [rodada final](TESTES-REAIS.md) do clock e da ventoinha; liberar os dois; medir o ajuste da memória de vídeo, com um
sim específico antes de cada escrita na placa. Fora: BIOS, PBO e voltagem.

## Assinatura do programa

Só pesquisa, de dezembro de 2026. Nada foi contratado. Sem assinatura, o Windows avisa que não conhece o programa.

| Opção | Custo | Para este projeto |
|---|---|---|
| [SignPath Foundation](https://signpath.org/terms) | Grátis | **Primeira escolha.** O nome que aparece é o da fundação |
| [Certum, na nuvem](https://shop.certum.eu/open-source-code-signing-on-simplysign.html) | 49 euros | Plano B. Mostra o nome real de quem assina |
| [Certum, com cartão próprio](https://shop.certum.eu/open-source-code-signing-code.html) | 25 euros, mais cartão e leitor | Pior: precisa do cartão ligado ao PC |
| [Azure Artifact Signing](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart) | Uns 10 dólares por mês | Não atende o Brasil |
| [Certificado comum (OV ou EV)](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options) | De 150 a mais de 400 dólares por ano | Caro, e o EV não tira mais o aviso na hora |
| [Microsoft Store, em MSIX](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options) | Grátis | Única sem aviso. O serviço e o ajudante de administrador podem não caber: falta estudar |

- **Nenhuma assinatura fora da Store tira o aviso na hora.** A reputação
  [pode levar semanas e centenas de instalações](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation),
  sempre com a mesma identidade.
- A SignPath pede licença aberta, nada de componente fechado, reputação que dê para conferir, verificação em duas etapas,
  desinstalação e uma página com a regra de assinatura. Ela também [compila a partir do
  repositório](https://signpath.io/product/open-source): o instalador já é montado
  no GitHub Actions desde a 0.15.0. O projeto é novo, e a reputação pode ser o motivo de um não.

Recomendação: pedir a SignPath. Se ela recusar, decidir se vale pagar a Certum e
mostrar o nome. A inscrição é do dono do projeto.

## Conectar IA (MCP)

Leitura, pedido de teste e plano de ajustes estão no app. MCP é o padrão que deixa
uma IA usar as ferramentas de um programa. Vem desligado.

- `coolhead-mcp.exe` (`crates/pcmon-mcp`), em Rust, com o [kit oficial](https://github.com/modelcontextprotocol/rust-sdk)
  (`rmcp`, Apache-2.0, com partes antigas em MIT). A IA abre o programa por stdio. Não abre porta de rede.
- Ele não lê nem muda nada sozinho: repassa a pergunta ao Coolhead aberto por um pipe que só aceita o mesmo usuário do
  Windows (`crates/pcmon-core/src/ai_link.rs`). Com o app fechado ou a conexão desligada, responde isso.

| Tipo | Ferramentas | Confirmação |
|---|---|---|
| Leitura | `ver_sensores`, `ver_pecas`, `ver_programas`, `ver_testes`, `ver_partidas`, `ver_ajustes`, `andamento_do_teste`, `andamento_do_plano` | Só ligar a conexão |
| Pedido | `pedir_teste`, `propor_plano` | Toda vez, dentro do Coolhead |

- O texto do pedido é do Coolhead. O motivo dado pela IA aparece entre aspas, como texto dela, curto e sem links.
- Plano (`app/src-tauri/src/ai/plan.rs`): só com os ajustes da lista fechada do Windows. Um item errado, repetido, sem
  motivo ou que já está ligado recusa o plano inteiro. O cartão mostra de cada item o valor de agora e o de depois, o
  motivo da IA entre aspas e o cuidado escrito pelo Coolhead. A pessoa tira itens, vê antes e depois, aplica ou recusa.
  Ao aplicar, segue o caminho da tela Otimizações: ponto de restauração, registro do valor antigo e Desfazer.
- No canal da IA não existe pergunta que aprove, aplique ou desfaça. Quem aplica é a janela do Coolhead. Limite
  conhecido: um programa mal-intencionado que já roda na conta da pessoa pode simular cliques, no Coolhead e em qualquer
  outro app. O cartão espera 1 segundo antes de aceitar um clique, para um clique perdido não responder.
- Sem "permitir sempre". Sem resposta em 2 minutos (10 no plano), recusa. Um pedido por vez. Depois de um não, nenhuma IA
  pede nada por 30 segundos; no segundo não seguido, 2 minutos; do terceiro em diante, 10 minutos. Um sim zera a conta. O registro `ia-pedidos.jsonl` guarda quem pediu. Com jogo em tela cheia, só pisca na barra de tarefas.
- Conectar: acha as IAs instaladas, a pessoa clica em Conectar e vê o passo que falta. Antes de mudar a configuração de
  uma IA, guarda uma cópia (as 5 últimas) e mexe só na parte do Coolhead. O Claude Code é configurado pelo comando dele.
- IAs da lista: Claude (aplicativo), Claude Code, ChatGPT e Codex (uma linha, dividem a mesma configuração), OpenBot e
  "Outra IA". O ChatGPT do navegador só aceita servidor remoto, então fica de fora.
- Só diz "Conectado" depois que a IA usa uma ferramenta, não quando ela só abre o programa.
- O nome da IA é o que ela mesma informa: serve para mostrar, não como segurança. Quem protege é o usuário do Windows, a
  chave de ligar e a confirmação. Com a chave ligada, um programa deste usuário que não foi desconectado pode ler.
- As respostas são montadas com uma lista fechada de campos. Nunca expor número de série, caminho de arquivo ou nome do
  usuário.
- Avisa ao ligar: o que a IA lê, inclusive nomes de programas abertos, pode ir para a empresa dela.

Falta: conversa real com cada IA; saber se o aplicativo do ChatGPT usa a conexão na conversa comum ou só no Codex; ver se
atualizar o Coolhead com uma IA aberta pede conversa nova. Ao desinstalar, só a parte do Coolhead sai da configuração do Claude, do Claude Code e do Codex.

## Personalidade

A Cunha (a peça do símbolo) é quem vive no app: morde na abertura, anda na ponta da curva, vira o selo de recorde e
muda de estado no topo quando há teste rodando ou peça quente. Tudo usa leitura real; sem leitura, não aparece.

- Contador de leituras do dia: conta só o que foi lido de verdade, uma vez por segundo, enquanto o app está aberto.
- Recorde: precisa passar o melhor teste anterior da mesma peça e da mesma versão do teste por mais que a margem de
  ruído (3 %; no disco, 15 %). O primeiro teste não é recorde.
- Retrato do teste: cada risco é o pior quadro de um pedaço do teste da placa. Só existe nos testes feitos a partir
  desta versão. "Salvar retrato" gera um PNG de 1080x1080 no lugar que a pessoa escolher; nada é enviado.
- Coral só no botão principal e em dado ao vivo. Azul só no estado frio.
- Com as animações do Windows desligadas, tudo aparece parado e pronto.
- Ícone: cada tamanho do `icon.ico` tem desenho próprio. Não usar `tauri icon`, que encolhe um só. `icon.rs` escolhe o
  tamanho pela escala da tela. O ícone perto do relógio segue a mesma regra.
- Minimizar, por qualquer caminho, tira a janela da barra de tarefas e deixa só o ícone perto do relógio
  (`app/src-tauri/src/tray.rs`). Leitura, overlay, atalhos, Modo Jogo e conexão de IA continuam; a tela para de
  desenhar. O X fecha de verdade. Se o Windows não confirmar o ícone, a janela só minimiza, para nunca sumir sem volta.
- Abrir junto com o Windows (`autostart.rs`, desligado por padrão): entrada `Coolhead` na chave
  [Run](https://learn.microsoft.com/windows/win32/setupapi/run-and-runonce-registry-keys) da conta, com um argumento que
  abre só o ícone. Abre sem pedir administrador; quem abre depois pelo atalho recebe o pedido como sempre. Desinstalar
  tira a entrada.
- Resumo depois do jogo (`alerts.rs`, ligado por padrão): aviso do Windows pelo próprio ícone
  ([Shell_NotifyIcon](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)), sem som, com
  as frases do cartão em Jogos. O clique abre Jogos. Esse tipo de aviso não aceita botões, então "Fechar" e "Ver sessão"
  ficam no cartão. Falta ver o aviso na tela: a máquina de teste silencia todos.
- Sem sons.

## Etapas

1. Núcleo, terminal e janela provisória (feito).
2. FPS com PresentMon e temperatura da CPU (lendo a CPU; falta teste de FPS com jogo).
3. Telas: Início Simples e Avançado e temas (feito). Ajustes tem Aparência, Atalhos, Alertas, Overlay e Conectar IA. Testes tem lista, andamento, resultado e histórico. Meu PC mostra as peças. Histórico guarda 30 dias.
4. Detecção de apps e jogos com programas abertos e ajustes de cada jogo (feito).
5. Atalhos e gravação de sessão, com histórico salvo, comparação e CSV (feito; falta conferir numa partida longa).
6. Sobreposição em jogo: janela nossa e painel dentro do jogo (painel e janela ligados ao app; falta testar em partida).
7. Benchmarks de CPU, memória, disco e GPU, com resultado salvo (feito). Sempre com aviso antes.
8. Instalador e releases: [plano](INSTALADOR.md).
9. Otimizações do Windows, limite de energia e teto de clock da placa (feito; o clock a mais e a ventoinha estão prontos e
   desligados, falta [prová-los](TESTES-REAIS.md)).
10. Conectar IA: leitura, pedido de teste e plano de ajustes do Windows (feito).
11. [Mais FPS](#mais-fps): recibo, processador e RAM feitos; clock a mais e memória de vídeo faltam.

As telas das etapas 4 a 7 dependem de desenho aprovado. O núcleo de cada uma pode ser feito antes.
