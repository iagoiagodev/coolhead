# Testes que precisam de um PC de verdade

As máquinas de nuvem não têm placa NVIDIA nem jogos. O que está aqui fica desligado, ou marcado como experimental, até
alguém fazer estes testes e anotar o resultado.

## A rodada que libera o clock a mais e a ventoinha

Uns 40 minutos, 20 deles jogando, com a pessoa clicando: [os 6 passos](#clock-a-mais-e-ventoinha-da-placa-nvidia), na versão
de teste. É só isso que falta para ligar os dois.

O resto confirma o que já está publicado e pode ficar para outro dia, em qualquer ordem:

| Parte | Tempo | O que fazer |
|---|---|---|
| Memória da placa, sem mudar nada | 5 min | [A conferência](#memória-da-placa-de-vídeo), com a placa de fábrica |
| Limite de energia, teto de clock e overlay em DirectX 12 | 45 min | [Os 6 passos](#limite-de-energia-e-teto-de-clock), no Coolhead publicado. A partida de 20 minutos do passo 2 também serve para [o overlay](#overlay-dentro-do-jogo-em-directx-12-e-vulkan) |
| Overlay em Vulkan | 25 min | Os mesmos passos do overlay, num jogo em Vulkan |

## Memória da placa de vídeo

Só confere e mede. Não muda nenhum ajuste e não pede administrador, mas usa a placa no máximo por 1 minuto de cada vez. Feche
os jogos. Com `cargo build --release --locked -p pcmon-cli`, rode três vezes seguidas:

```powershell
target\release\pcmon-cli.exe vram 60
```

Esperado: 0 bits errados nas três, e a velocidade variando menos de 2% entre elas. Se variar mais, a regra do teste precisa
mudar antes de qualquer ajuste. Um bit errado com a placa de fábrica é sinal de problema na placa: pare aqui.

Medir quanto o clock da memória sobe para cada MHz pedido escreve na placa. Fica para depois, com um sim só para isso.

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

Já passou numa RTX 4060 com driver 621.47, direto no `coolhead-ajustes.exe`, sem passar pela tela:

- Clock: parar no primeiro passo, ir até +45 (uns 155 s, máximo de 79 °C) e encerrar o app. Voltou em 0,2 s.
- Ventoinha em 60%: chega lá em uns 15 s e fica. Desfazer em 0,4 s, e em 0,2 s ao encerrar o app. Encerrando o
  `coolhead-ajustes.exe`, continua fixa até o Desfazer, que devolve o automático. Depois desse teste, a conferência ficou
  mais rígida; os passos 1 e 2 abaixo passam por ela.

Pela tela, na mesma placa, em 29/12/2026, sem dar administrador ao app (só o pedido do Windows ao aplicar):

- Passos 1, 2 e 3: passaram. A ventoinha volta ao automático em cerca de 1 s ao desfazer, ao fechar o app e ao parar o
  teste. O clock voltou em até 3 s.
- Passo 4: o teste foi até o fim em 2 min 20 s, com +45 MHz e 80%, e máximo de 80 °C, no limite do corte. Desfazer os dois
  juntos também passou. **Faltam os 20 minutos de jogo.**
- Passos 5 e 6: faltam.

Precisa de: computador de mesa com uma placa NVIDIA só, administrador, trabalho salvo e jogos fechados. Feche também o MSI
Afterburner e parecidos. Leva uns 40 minutos, com um desligamento no fim. A imagem pode piscar, e o PC pode
travar ou reiniciar.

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
| 1. Só a ventoinha, em 40%. Depois, Desfazer | Um pedido do Windows, só ao aplicar. A tela mostra 40% e "Vale com o Coolhead aberto". Ao desfazer, automática em até 5 s |
| 2. Só a ventoinha, em 100%. Depois, Sair pelo ícone e abrir de novo | Automática em segundos. No histórico: "Acabou ao fechar o Coolhead" |
| 3. Ventoinha em 80% e clock em +45, juntos. "Parar o teste" no meio | "Você parou o teste. A placa voltou ao de fábrica." |
| 4. O mesmo, até o fim, e 20 minutos de um jogo offline | Uns 3 minutos de teste e "Agora: +45 MHz". No jogo, imagem sem defeito, e os dois ainda ligados no fim |
| 5. Sem desfazer, suspender o PC e acordar | Os dois de fábrica: "Acabou quando o PC dormiu" |
| 6. Ventoinha em 60% e clock em +15. Depois, Desligar e ligar o PC, com a inicialização rápida ligada | De fábrica, e o motivo no histórico: o Coolhead fechou ou o PC desligou |

O corte de calor fica 3 °C abaixo do limite que a placa informa (83 °C na RTX 4060, corte em 80 °C). Se a placa já trabalha
quente, os passos 3 e 4 podem parar com o aviso de calor. Isso é o esperado: não é defeito. Por isso a ventoinha fica em 80%
no jogo: no teste de +45, a placa sozinha já a levou a 82%.

Depois de ligar o PC, se o Coolhead instalado abrir sozinho, saia dele antes de abrir o de teste.

Reiniciar não precisa de um passo só para ele: desligar com a inicialização rápida é o caso mais difícil, porque o Windows
guarda parte do estado do driver.

Se algo ficar errado, use Desfazer. Se não resolver, reinicie o PC e confira de novo.

Anote a placa, a versão do driver, o que cada passo deu e o que saiu diferente. Com tudo certo, ligue a opção em
`installer\montar.ps1` e mude o esperado em `installer\testar.ps1`.

## Overlay dentro do jogo em DirectX 12 e Vulkan

Numa RTX 4060, com driver 621.47 e programas nossos fora da tela, já passou em DirectX 11, DirectX 12 e Vulkan: aparecer e
sair, redimensionar, entrar duas vezes e queda do Coolhead. Em Vulkan, também com as camadas do Overwolf e do OBS.
Com o FPS Monitor instalado, o overlay fica por cima da janela nos jogos em Vulkan. Falta um jogo de verdade.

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
