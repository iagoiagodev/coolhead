# Instalador e releases

Objetivo: releases com um setup que funciona sem internet e instala tudo.
Montar: `installer\montar.ps1` (sai em `target\instalador\Coolhead-Setup.exe`).

Testado em 28/12/2026 com a versão 0.6.0, duas vezes, em máquinas limpas do GitHub Actions. Passaram:

- **Windows Server 2025, sem WebView2:** instalar, FPS igual ao do nosso programa de teste (na tela, na gravação e no
  overlay), resposta dos discos, queda do app e do serviço, arquivo trocado, vir da versão anterior com o serviço
  antigo, desinstalar sem sobras, Modo Jogo (ligar, desfazer, queda no meio, desinstalar) e Testar antes e depois.
- **Windows 11 ARM, com o app de x64 emulado:** aplicar e desfazer os ajustes, Limpeza, Inicialização com a entrada de
  verdade no Windows e Testar antes e depois com um ajuste.

No Server, o teste dá à conta comum a permissão de trocar o plano de energia que o Windows 11 já dá. O jogo e os
programas de fundo são nossos. Falta ver num PC real: placa de vídeo, disco físico, jogo de verdade e anti-cheat.
Repita com o fluxo "Testar instalador", que aceita um release em rascunho.

A busca de atualização também passou, com um servidor local imitando o GitHub: achar, baixar, trocar de versão e reabrir.

## Arranjo: Inno por fora, Velopack por dentro

| Parte | Faz | Permissão |
|---|---|---|
| Inno Setup (`Coolhead-Setup.exe`) | WebView2, PawnIO, serviço dos sensores; depois chama o pacote do Velopack | Um pedido do Windows |
| Velopack | Instala o app na pasta do usuário (`%LocalAppData%`) e cuida das atualizações | Nenhuma |

Só Velopack não serve: ele [baixa os pré-requisitos](https://docs.velopack.io/packaging/bootstrapping) em vez de
levar junto, e o [Setup dele](https://docs.velopack.io/packaging/operating-systems/windows) é por usuário, sem administrador.

Cuidados:

- O Inno roda como usuário comum. Só `coolhead-sensores ligar` pede administrador, uma vez, e instala o serviço, o
  PresentMon dele e, em AMD Ryzen, o PawnIO (se faltar ou for antigo). Se a pessoa recusar, o app fica instalado sem
  essas leituras.
- Só o Velopack cria entrada em "Aplicativos instalados". Ele regrava a dele a cada atualização, então uma
  entrada do Inno viraria duplicata.
- O Velopack não atualiza o serviço, que fica em Arquivos de Programas. O app confere a versão e mostra um convite só
  quando o serviço mudou (`SERVICE_VERSION`). Se a pessoa recusar, o serviço antigo continua funcionando.
- `montar.ps1` compila o serviço primeiro e grava o SHA-256 dele no app, que só instala esse arquivo.
- Ao desinstalar, o serviço mostra o pedido do Windows e se remove. Se a pessoa recusar, ele fica, parado sem ler
  nada. O PawnIO sempre fica, porque outros programas podem usar.
- Também ao desinstalar, a ligação com as IAs sai das configurações delas, e uma cópia do app na pasta temporária
  pergunta dos ajustes: o Velopack só espera um minuto, e a pessoa pode demorar.

## O que vai dentro

| Item | Regra |
|---|---|
| WebView2 | A Microsoft [permite levar o instalador completo](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). O arquivo atual tem 295 MB, quase todo o tamanho do setup. Instala só se faltar. |
| Visual C++ | Dispensado: `+crt-static` em `.cargo/config.toml`. `montar.ps1` para se um programa ainda pedir. |
| PresentMon | MIT. Já está no projeto, com a licença. |
| PawnIO | Instalador oficial, sem mudar nada: binário proprietário, [redistribuição permitida; o autor recomenda mandar baixar em pawnio.eu](https://github.com/namazso/PawnIO.Modules/wiki/Using-PawnIO-Modules). Se já houver versão igual ou mais nova, não mexer. Silencioso: `-install -silent`. |
| Licenças | PresentMon, Figtree, hudhook, MinHook, módulos do PawnIO e o próprio Velopack (MIT). |
| RTSS | Não entra. |

O uso de um serviço para ler o PawnIO sem administrador é a
[solução recomendada pelo autor](https://github.com/namazso/PawnIO.Setup/issues/12).

## Atualização automática

O app lê os releases do próprio [repositório](https://github.com/iagoiagodev/coolhead), sem token
(`app/src-tauri/src/updates.rs`). Procura ao abrir e a cada 6 horas, baixa e oferece reiniciar; se a pessoa
ignorar, a versão nova entra na próxima abertura.

Cada release precisa destes arquivos de `target\instalador`: `Coolhead-Setup.exe`, e de `velopack\` o
`releases.win.json` e os `.nupkg`. Pré-release não chega a quem já tem o app.

Para testar sem publicar, compile com `COOLHEAD_REPO` apontando para um servidor local que imite o GitHub.

## Aviso do Windows

Sem assinatura, o SmartScreen mostra "O Windows protegeu o computador" e a reputação
[recomeça a cada versão](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation).
O Smart App Control, quando ligado, pode bloquear de vez. Certificado comum ou EV também não tira o aviso na hora.
A assinatura barata da Microsoft [não atende o Brasil](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart).

## Teste antes de publicar

A Sandbox [não existe no Windows Home](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/), então:

1. Máquina limpa do GitHub Actions: instalar sem abrir janela, conferir arquivos, serviço, atualização de uma versão
   para outra e desinstalação. É Windows Server e pode já ter o WebView2, então não prova tudo.
2. Windows 11 do GitHub Actions (ARM, com o app de x64 emulado): `installer/testar-ajustes.mjs` usa a aba Otimizações
   do app instalado e confere no Windows os valores, o ponto de restauração, o Desfazer, a queda no meio e a pergunta
   ao desinstalar. `installer/testar-cuidados.mjs` faz o mesmo com a Inicialização e a Limpeza, com programas e arquivos
   nossos.
3. `installer/testar-leitura.mjs`: app sem administrador, FPS comparado com o de um programa nosso, gravação, overlay,
   discos, quedas, arquivos trocados e desinstalação. `installer/testar-jogo.mjs`: Modo Jogo e Testar antes e depois, com
   programas nossos no papel do jogo e dos programas de fundo.
4. `installer/testar-atualizacao.ps1 -Package`: vem de uma versão publicada com o serviço antigo, recusa e aceita o
   convite. Depois de publicar, o fluxo "Testar atualização" repete pelo caminho real.
5. Windows 11 limpo, em máquina virtual ou outro PC, com a internet desligada.
6. PC que já tem o PawnIO.
7. Só publicar depois de aprovado.

## Falta

1. Testar num Windows 11 comum e num PC que já tem o PawnIO.
2. Temperatura de disco num PC de verdade, comparada com outro programa.
