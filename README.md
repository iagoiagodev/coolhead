<div align="center">
  <img src="app/src-tauri/icons/128x128.png" width="96" alt="">
  <h1>Coolhead</h1>
  <p>Monitor de PC para Windows: temperatura, uso, consumo e FPS, sem complicação.</p>
</div>

![Tela inicial do Coolhead no modo Simples](docs/imagens/simples.png)

**[Baixar a versão mais recente](https://github.com/iagoiagodev/coolhead/releases/latest)**: abra o
`Coolhead-Setup.exe`. O programa ainda não tem assinatura paga, então o Windows pode mostrar "O Windows protegeu o
computador": clique em Mais informações e em Executar assim mesmo. Depois de instalado, ele se atualiza sozinho.

## O que já faz

- **Modo Simples:** diz se o processador e a placa de vídeo estão normais, perto do limite ou quentes.
- **Modo Avançado:** uso, clock, temperatura, consumo, memória, discos e rede, com mínimo, máximo e gráfico.
- **Testes:** processador, placa de vídeo, memória e disco, com histórico e comparação com o teste
  anterior. Os pontos só valem dentro do Coolhead.
- **Jogos:** grava a partida e mostra FPS, resumo e recordes, com atalhos de teclado. O FPS precisa da
  permissão de administrador. Abra uma gravação para ver as curvas, anotar o que mudou, salvar em CSV ou comparar com
  outra do mesmo jogo.
- **Histórico:** temperatura, uso e memória dos últimos 30 dias, quando cada peça esquentou e exportação em CSV. Guarda uma
  leitura por minuto com o Coolhead aberto, só no seu PC.
- **Conectar IA:** o Claude, o ChatGPT, o Codex, o OpenBot e outros programas com MCP leem as temperaturas, os
  programas abertos, as partidas, os testes e os ajustes, podem pedir um teste e montar um plano de ajustes. O teste só começa e o
  plano só vale com o seu clique no Coolhead, onde você tira o que não quiser. Desligado por padrão.
- **Otimizações:** quatorze ajustes do Windows para jogos, privacidade, menu, barra, animações e rede. Marque em vários
  grupos e aplique tudo junto. "Ver antes e depois" é só uma prévia: mostra como fica, sem mudar nada. Ao
  aplicar, cria um ponto de restauração, guarda o valor antigo e desfaz quando você quiser. As fontes de cada ajuste estão
  no [plano](docs/PLANO.md). Com uma placa NVIDIA, também dá para baixar o limite de energia e pôr um teto de clock:
  menos calor, consumo e barulho, com possível perda pequena de desempenho.
- **Modo Jogo:** quando um jogo escolhido abre, põe prioridade alta e o plano de alto desempenho e pede para fechar os
  programas que você marcou. Desfaz tudo quando o jogo fecha. Vem desligado. Também mostra quais programas mais usaram o
  processador durante o jogo.
- **Testar FPS no jogo:** mede com e sem a mudança, em três gravações de 1 minuto de cada jeito, no seu jogo.
  Mostra o que mudou, FPS, temperatura e consumo da placa, com o botão de desligar. Se os números se misturam, diz
  "Sem diferença".
- **Resumo depois do jogo:** quando o jogo fecha, um aviso do Windows mostra o FPS e as temperaturas da partida. Desliga em
  Ajustes, Alertas.
- **Inicialização e Limpeza:** desliga e religa o que abre junto com o Windows, sem desinstalar, e apaga arquivos
  temporários sem uso há mais de 7 dias, depois de mostrar a lista. A limpeza não dá para desfazer.
- **Perto do relógio:** minimizar guarda o Coolhead ao lado do relógio, ainda lendo tudo. Também pode abrir junto com o
  Windows, já ali: ligue em Ajustes, Aparência. Clique no ícone para abrir; o
  botão direito mostra o overlay e Sair. O X fecha de verdade.
- **Meu PC:** processador, placa-mãe, BIOS, memória, placa de vídeo e discos. Avisa quando a memória RAM está abaixo da
  velocidade que ela anuncia.
- **Sem invenção:** sensor sem leitura aparece sem leitura e diz o motivo, nunca com zero ou estimativa.
- **Overlay no jogo (experimental):** FPS, média, 1% e 0,1% low e temperaturas, em cinco estilos, com
  atalhos. Jogos de 64 bits em DirectX 11, DirectX 12 ou Vulkan. Desligado por padrão e recusado em jogo com anti-cheat.
- **Overlay em qualquer janela:** a pessoa escolhe um app aberto e o overlay fica por cima dele, sem
  entrar no programa. Não aparece em tela cheia exclusiva. Jogo em OpenGL, DirectX 9 ou 32 bits, ou
  com regras que proíbem mexer nele, usa este modo sozinho quando a pessoa liga.
- Quatro temas, claro e escuro, °C ou °F.

![Modo Avançado](docs/imagens/avancado.png)

As imagens usam dados de exemplo.

## O que funciona em cada PC

| Leitura | Precisa de |
|---|---|
| Uso, memória, discos, rede e peças | Nada |
| Temperatura e saúde dos discos | Administrador e um disco que informe |
| Placa de vídeo NVIDIA | Driver da NVIDIA |
| Placa de vídeo AMD ou Intel | Driver do fabricante. **Ainda não testado em hardware real** |
| Temperatura e consumo do processador AMD | Ryzen e administrador |
| Temperatura e consumo do processador Intel | Modelo com sensor do processador inteiro e administrador. **Ainda não testado em hardware real** |
| Ventoinhas, temperaturas e 3,3 V da placa-mãe | Computador de mesa, chip Nuvoton ou ITE conhecido e administrador. **Ainda não testado em hardware real** |
| FPS no overlay | Jogo em DirectX 11, DirectX 12 ou Vulkan, de 64 bits |
| FPS na tela do app, em Jogos e no overlay por cima da janela | Administrador |

Na placa-mãe, o chip não diz o que está ligado em cada entrada. Por isso os nomes são "Ventoinha 1" e "Sensor 1", e uma
entrada vazia pode mostrar uma temperatura sem sentido. Uma ventoinha aparece depois de girar pela primeira vez. As outras
tensões não aparecem, porque a conta muda em cada placa-mãe.

Precisa de Windows 10 (1809) ou 11, de 64 bits.

O Coolhead pede a permissão de administrador do Windows toda vez que abre. Se você recusar, ele abre assim mesmo, com o
que funciona sem ela, e só pede de novo na próxima vez. Numa conta comum, em que outra pessoa digita a senha de
administrador, ele continua aberto na sua conta, sem a permissão.

O que falta está no [plano](docs/PLANO.md).

## Segurança e privacidade

- As leituras ficam no seu PC. O app só acessa a internet para procurar atualização neste repositório.
- A IA conectada não aplica, não desfaz e não confirma nada: só propõe ajustes da lista fechada do Coolhead.
- Com a conexão de IA ligada, o que a IA lê vai para a empresa dela. A conexão não abre porta de rede, só
  aceita programas do seu usuário neste PC e não passa número de série, caminho de arquivo nem seu nome.
- Um serviço nosso lê o que o Windows só mostra a administradores: FPS, com o
  [PresentMon](https://github.com/GameTechDev/PresentMon) da Intel, saúde dos discos, processador e placa-mãe. Ele só
  envia números ao app, não recebe comandos e fica parado com o app fechado.
- O processador e a placa-mãe usam o driver [PawnIO](https://pawnio.eu), instalado só em PCs com AMD Ryzen ou com um
  Intel que o Coolhead sabe ler. Por ele, o Coolhead só lê: não muda nada no processador nem na placa-mãe.
- Na placa de vídeo NVIDIA, e só depois da sua confirmação, o Coolhead pode baixar o limite de energia e pôr um teto de
  clock. Os dois têm Desfazer. Ele não aumenta o clock e não muda tensão nem ventoinha.
- O serviço liga e se atualiza quando o Coolhead abre como administrador. Quem desmarca a leitura no instalador fica
  sem ele, até ligar pelo app.
- Links, programas de IA e o que o Modo Jogo reabre abrem com a sua permissão comum, não como administrador.
- Os ajustes do Windows só mudam depois da sua confirmação. O programa que faz a mudança abre na hora,
  aceita só ordens de uma lista fechada e fecha. Defender, firewall e Windows Update nunca são alterados.
- Ao desinstalar, o Coolhead sai das configurações das IAs e pergunta se você quer desfazer os ajustes.
- Alguns anti-cheats podem não aceitar drivers desse tipo. Sem ele, o resto do app funciona.

## Desenvolvimento

Rust, com Tauri 2 na janela e React na tela. Precisa de Rust, Node.js e das ferramentas de C++ do Visual Studio.

```powershell
# abrir o app
cargo build -p pcmon-service -p pcmon-ingame -p pcmon-mcp -p pcmon-tweaks
cd app
npm install
npm run tauri dev

# só a tela, no navegador, com dados de exemplo
npm run dev   # http://localhost:1420/?estado=ok (atencao, quente, semleitura, semplaca, duasplacas, intel, carregando)
```

```powershell
# sensores no terminal
cargo run -p pcmon-cli -- watch         # com --fps, em terminal de administrador
cargo run -p pcmon-cli -- info          # peças do PC
cargo run -p pcmon-cli -- apps          # programas abertos e uso de cada um
cargo run -p pcmon-cli -- hotkeys       # os atalhos padrão estão livres?

# testes de desempenho das peças (pesado, uns 3 minutos)
cargo run --release -p pcmon-cli -- test target/desempenho

# testes do código
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cd app; npm test
```

O instalador é montado por `installer\montar.ps1`. Detalhes em [docs/INSTALADOR.md](docs/INSTALADOR.md).

## Licença

O código do Coolhead usa a licença [MIT](LICENSE), menos `crates/pcmon-core/src/super_io.rs`, que é MPL-2.0. Os projetos abaixo seguem a própria licença.

## Projetos usados

[Intel PresentMon](https://github.com/GameTechDev/PresentMon) (MIT),
[PawnIO](https://github.com/namazso/PawnIO) e o
[módulos para AMD, Intel e placa-mãe](crates/pcmon-core/pawnio/ORIGEM.md) (LGPL-2.1),
[LibreHardwareMonitor](third_party/librehardwaremonitor/ORIGEM.md) (MPL-2.0), de onde vêm as tabelas dos chips de placa-mãe,
[ADLX](https://github.com/GPUOpen-LibrariesAndSDKs/ADLX) da AMD (MIT),
[Level Zero](https://github.com/oneapi-src/level-zero) da Intel (MIT),
[Tauri](https://tauri.app), [Velopack](https://velopack.io) (MIT),
[hudhook](https://github.com/veeenu/hudhook) (MIT), [ash](https://github.com/ash-rs/ash) (MIT ou Apache-2.0),
[rmcp](https://github.com/modelcontextprotocol/rust-sdk) (Apache-2.0), o kit oficial do MCP,
[toml_edit](https://github.com/toml-rs/toml) (MIT ou Apache-2.0) e a fonte
[Figtree](third_party/figtree/OFL.txt) (OFL).
