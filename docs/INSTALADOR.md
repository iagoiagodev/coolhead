# Instalador e releases

Pedido em 27/12/2026: releases com um setup que funciona sem internet e instala tudo.
Montar: `installer\montar.ps1` (sai em `target\instalador\Coolhead-Setup.exe`). Nada foi publicado.

Testado em 27/12 no PC de teste, sem administrador e com a leitura do processador desmarcada: instalar, abrir,
atualizar pelo `Update.exe` de 0.1.0 para 0.1.1 e desinstalar sem sobras. Falta testar: serviço, PawnIO,
WebView2 em PC que não tem, e o app procurando atualização sozinho (ainda não existe no código).
## Arranjo: Inno por fora, Velopack por dentro

| Parte | Faz | Permissão |
|---|---|---|
| Inno Setup (`Coolhead-Setup.exe`) | WebView2, PawnIO, serviço dos sensores; depois chama o pacote do Velopack | Um pedido do Windows |
| Velopack | Instala o app na pasta do usuário (`%LocalAppData%`) e cuida das atualizações | Nenhuma |

Só Velopack não serve: ele [baixa os pré-requisitos](https://docs.velopack.io/packaging/bootstrapping) em vez de
levar junto, e o [Setup dele](https://docs.velopack.io/packaging/operating-systems/windows) é por usuário, sem administrador.

Cuidados:

- O Inno roda como usuário comum. Só `coolhead-sensores ligar` pede administrador, uma vez, e instala o PawnIO
  (se faltar ou for antigo) e o serviço. Se a pessoa recusar, o app fica instalado sem essa leitura.
- Só o Velopack cria entrada em "Aplicativos instalados". Ele regrava a dele a cada atualização, então uma
  entrada do Inno viraria duplicata.
- O Velopack não atualiza o serviço, que fica em Arquivos de Programas. Falta o app conferir a versão e pedir
  permissão de novo só quando o serviço mudar.
- Ao desinstalar, o serviço mostra o pedido do Windows e se remove. Se a pessoa recusar, ele fica, parado sem ler
  nada. O PawnIO sempre fica, porque outros programas podem usar.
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

O código fica privado e os releases vão para um repositório público só com os arquivos prontos
(`coolhead-releases`). Ler releases de repositório privado
[exige um token](https://docs.velopack.io/integrating/update-sources), e um token dentro do app pode ser extraído
por qualquer pessoa. Falta aprovar o repositório público.

## Aviso do Windows

Sem assinatura, o SmartScreen mostra "O Windows protegeu o computador" e a reputação
[recomeça a cada versão](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation).
O Smart App Control, quando ligado, pode bloquear de vez. Certificado comum ou EV também não tira o aviso na hora.
A assinatura barata da Microsoft [não atende o Brasil](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart).

## Teste antes de publicar

A Sandbox [não existe no Windows Home](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/),
que é o de teste.

1. Máquina limpa do GitHub Actions: instalar sem abrir janela, conferir arquivos, serviço, atualização de uma versão
   para outra e desinstalação. É Windows Server e pode já ter o WebView2, então não prova tudo.
2. Windows 11 limpo, em máquina virtual ou outro PC, com a internet desligada.
3. PC de teste, com o PawnIO já instalado.
4. Só publicar depois de aprovado.

## Ordem

1. Testar o serviço dos sensores no PC de teste.
2. `+crt-static` e build final.
3. Velopack: pacote, atualização e desinstalação.
4. Inno por fora.
5. Testes acima, depois o primeiro release.
