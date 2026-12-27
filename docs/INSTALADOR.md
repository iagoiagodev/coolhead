# Instalador e releases

Pedido em 27/12/2026: releases com um setup que funciona sem internet e instala tudo. Este arquivo
é o plano; nada daqui foi feito ainda.

## Arranjo: Inno por fora, Velopack por dentro

| Parte | Faz | Permissão |
|---|---|---|
| Inno Setup (`Coolhead-Setup.exe`) | WebView2, PawnIO, serviço dos sensores; depois chama o pacote do Velopack | Um pedido do Windows |
| Velopack | Instala o app na pasta do usuário (`%LocalAppData%`) e cuida das atualizações | Nenhuma |

Só Velopack não serve: ele [baixa os pré-requisitos](https://docs.velopack.io/packaging/bootstrapping) em vez de
levar junto, e o [Setup dele](https://docs.velopack.io/packaging/operating-systems/windows) é por usuário, sem administrador.

Cuidados:

- O Inno chama o Velopack como o usuário normal (`runasoriginaluser`), não como administrador. Conferir o caso
  em que a permissão é dada com a conta de outra pessoa.
- Os dois criam entrada em "Aplicativos instalados". Tem que sobrar uma, também depois de atualizar.
- O Velopack não atualiza o serviço, que fica em Arquivos de Programas. O app confere a versão e só pede
  permissão de novo quando o serviço mudar.
- Desinstalar remove app e serviço. O PawnIO fica, porque outros programas podem usar; perguntar.

## O que vai dentro

| Item | Regra |
|---|---|
| WebView2 | A Microsoft [permite levar o instalador completo](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). Cerca de [127 MB](https://v2.tauri.app/distribute/windows-installer/). Instalar só se faltar. |
| Visual C++ | Tentar dispensar, compilando com `+crt-static`. Hoje só `coolhead-sensores.exe` pede `VCRUNTIME140.dll`; falta conferir a DLL do painel. |
| PresentMon | MIT. Já está no projeto, com a licença. |
| PawnIO | Instalador oficial, sem mudar nada: binário proprietário, [redistribuição permitida; o autor recomenda mandar baixar em pawnio.eu](https://github.com/namazso/PawnIO.Modules/wiki/Using-PawnIO-Modules). Se já houver versão igual ou mais nova, não mexer. Conferir as opções de instalação silenciosa. |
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
