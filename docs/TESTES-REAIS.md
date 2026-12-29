# Testes que precisam de um PC de verdade

As máquinas de nuvem não têm placa NVIDIA nem jogos. O que está aqui fica desligado, ou marcado como experimental, até
alguém fazer estes testes e anotar o resultado.

## Limite de energia e teto de clock

Feito numa RTX 4060, sem carga pesada, direto no `coolhead-ajustes`, lendo a placa com o `nvidia-smi`. Passou, e por isso
os dois estão ligados desde a 0.14.0.

| Momento | Limite | Clock |
|---|---|---|
| Antes | 115 W | 2490 MHz |
| Aplicar 100 W e 2175 MHz | 100 W em cerca de 1 s | 2175 MHz, estável por 11 s |
| Desfazer | 115 W em cerca de 1 s | 2490 MHz |

Falta, com o Coolhead publicado, 0.14.0 ou mais novo, em Otimizações, Avançado, Placa de vídeo:

| Passo | Esperado |
|---|---|
| 1. Marcar os dois, ver antes e depois e aplicar | Um pedido do Windows, e a tela com "Vale até reiniciar o PC" |
| 2. Jogar 20 minutos | Consumo perto do limite escolhido, clock abaixo do teto e imagem sem defeito |
| 3. Reiniciar o PC e abrir o Coolhead | Os dois desligados, e o motivo no histórico |
| 4. Aplicar de novo, Desligar e ligar o PC, com a inicialização rápida do Windows ligada | Energia com o valor real da placa. No teto, "Pode não valer mais" ou desligado |
| 5. O passo 4, suspendendo o PC em vez de desligar | O mesmo |
| 6. Desfazer | Valores de fábrica no `nvidia-smi` |

## Clock a mais e ventoinha da placa NVIDIA

Precisa de: computador de mesa com uma placa NVIDIA só, administrador, trabalho salvo e jogos fechados. Feche também o MSI
Afterburner e parecidos. Leva uns 30 minutos. A imagem pode piscar, e o PC pode travar ou reiniciar.

Montar numa pasta nova, fora do pacote publicado:

```powershell
cargo build --release --locked -p pcmon-service -p pcmon-mcp -p pcmon-ingame
cargo build --release --locked -p pcmon-tweaks --features placa-vigia
$env:COOLHEAD_SERVICE_HASH = (Get-FileHash target\release\coolhead-sensores.exe).Hash
$env:COOLHEAD_TWEAKS_HASH = (Get-FileHash target\release\coolhead-ajustes.exe).Hash
cargo build --release --locked -p pcmon-app --features tauri/custom-protocol,pcmon-tweaks/placa-vigia
```

Copie `pcmon-app.exe`, `coolhead-sensores.exe`, `coolhead-ajustes.exe`, `coolhead-mcp.exe` e `coolhead_ingame.dll` para a
pasta de teste.

Antes: feche o Coolhead instalado, pelo Sair do ícone perto do relógio. A versão de teste usa os mesmos dados dele. Num
terminal, deixe rodando, só para ler:

```powershell
nvidia-smi --query-gpu=temperature.gpu,fan.speed,clocks.gr --format=csv -l 1
```

Abra `pcmon-app.exe` e vá em Otimizações, Avançado, Placa de vídeo. Pare se um passo não der o esperado.

| Passo | Esperado |
|---|---|
| 1. Só a ventoinha, em 60% | Um pedido do Windows. Em uns 15 s, `fan.speed` perto de 60, e a tela logo com "Vale com o Coolhead aberto" |
| 2. Desfazer | Sem outro pedido. A placa volta a mandar na ventoinha em até 5 s |
| 3. Ventoinha em 60% e Sair pelo ícone | Volta para a automática em segundos. Ao abrir de novo: "Acabou ao fechar o Coolhead" |
| 4. Ventoinha em 60% e encerrar `pcmon-app.exe` no Gerenciador | O mesmo do passo 3 |
| 5. Clock em +15 | Uns 75 s de teste, e depois "Agora: +15 MHz" |
| 6. Desfazer | "De fábrica", sem outro pedido |
| 7. Clock em +45 e "Parar o teste" no meio | "Você parou o teste. A placa voltou ao de fábrica." |
| 8. Clock em +45, até o fim | Uns 2 minutos e meio de teste, passo a passo, e "Agora: +45 MHz". Se errar, volta sozinho e avisa |
| 9. Com +45 ligado, suspender o PC e acordar | "Acabou quando o PC dormiu", e o clock de fábrica |
| 10. Com +45 ligado, reiniciar o PC | De fábrica, e o motivo no histórico: o Coolhead fechou ou o PC reiniciou |
| 11. O passo 10, com Desligar em vez de reiniciar | O mesmo, inclusive com a inicialização rápida do Windows ligada |
| 12. Ventoinha em 60% e encerrar `coolhead-ajustes.exe` como administrador | O ajuste continua na tela. Desfazer pede administrador e devolve o automático |
| 13. Ventoinha em 40% e +45, com um jogo offline por 20 minutos | Sem defeito na imagem. Se chegar a 3 °C do alvo da placa, os dois voltam ao de fábrica, com o aviso de calor |

O corte de calor fica 3 °C abaixo do limite que a placa informa (83 °C na RTX 4060, corte em 80 °C). Se a placa já trabalha
quente, o passo 8 pode parar com o aviso de calor. Isso é o esperado: não é defeito.

Já feito numa RTX 4060 com driver 621.47, direto no `coolhead-ajustes.exe`, sem passar pela tela:

| O que | Resultado |
|---|---|
| Clock: parar no primeiro passo (+15) | Passou. De fábrica em 0,2 s |
| Clock: +45 até o fim | Passou. Uns 155 s, máximo de 79 °C |
| Clock: encerrar o app com +45 ligado | Passou. De fábrica em 0,2 s |
| Ventoinha em 60% | Falhou: o Coolhead conferia a velocidade antes de a ventoinha acabar de acelerar, desistia e voltava para a automática. Corrigido |
| Ventoinha em 60%, com uma primeira correção | Passou. Chegou a 60% e ficou; Desfazer em 0,4 s |
| Ventoinha: encerrar o app, com a primeira correção | Passou. Automática em 0,2 s |
| Ventoinha: encerrar o `coolhead-ajustes.exe`, com a primeira correção | Passou. Continuou fixa, e o Desfazer devolveu o automático |

A primeira correção também confere a velocidade pedida. A que ficou no código é mais rígida: exige o valor exato e olha cada
ventoinha.

Ainda falta:

- Ventoinha: repetir os passos 1 a 4 e 12 com a correção que ficou no código. Teste também 40% e
  100%, para ver se a placa confirma exatamente o valor pedido.
- Clock: suspender, reiniciar e desligar com a inicialização rápida (passos 9 a 11).
- Os dois: jogo por 20 minutos (passo 13) e o caminho inteiro pela tela.

Se algo ficar errado, use Desfazer. Se não resolver, reinicie o PC e confira de novo.

Anote a placa, a versão do driver, o que cada passo deu e o que saiu diferente. Com tudo certo, ligue a opção em
`installer\montar.ps1` e mude o esperado em `installer\testar.ps1`.

## Overlay dentro do jogo em DirectX 12 e Vulkan

Use o Coolhead publicado, 0.12.0 ou mais novo. Precisa de um jogo de 64 bits **offline e sem anti-cheat** em DirectX 12 e
outro em Vulkan. Quem joga decide se quer testar: o painel entra no jogo, e em jogo on-line isso pode dar banimento.

| Passo | Esperado |
|---|---|
| 1. Abrir o jogo e ligar o overlay para ele em Ajustes, Overlay | O painel aparece dentro do jogo em até 15 s |
| 2. Comparar o FPS com o do próprio jogo | Números próximos |
| 3. Mudar estilo e posição, esconder e mostrar pelos atalhos | Muda na hora, sem travar |
| 4. Trocar a resolução, entrar e sair da tela cheia, usar Alt+Tab | O painel continua ou volta em segundos |
| 5. Jogar 20 minutos | Sem travar, sem cores trocadas e sem queda clara de FPS |
| 6. Fechar o Coolhead com o jogo aberto | O painel some e o jogo continua |
| 7. Fechar o jogo | Fecha normalmente, sem aviso de erro |

Se o painel não aparecer por dentro, ele vai para cima da janela do jogo: é o plano B, não um defeito. Anote o jogo, a
placa, o driver e se o HDR estava ligado.
