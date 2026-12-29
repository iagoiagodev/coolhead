import { useEffect, useState } from "react";
import { Cunha } from "./parts";
import { DEMO } from "./useBench";

const SEEN_KEY = "coolhead-novidades";
/** O que mudou em cada versão, em até quatro linhas. */
const NEWS: Record<string, string[]> = {
  "0.19.1": [
    "Correção: com o FPS Monitor instalado, o overlay podia derrubar jogos em Vulkan. Agora ele fica por cima da janela.",
  ],
  "0.19.0": [
    "Agora dá para abrir o Coolhead junto com o Windows, direto ao lado do relógio. Ligue em Ajustes, Aparência.",
    "Quando o jogo fecha, um aviso do Windows mostra o FPS e as temperaturas da partida. Clique nele para ver mais.",
    "Não quer o aviso? Desligue em Ajustes, Alertas.",
  ],
  "0.18.0": [
    "Histórico: veja temperatura, uso e memória da última hora até os últimos 30 dias.",
    "A lista mostra quando uma peça chegou perto do limite de calor, por quanto tempo e com qual jogo aberto.",
    "Dá para exportar tudo num arquivo CSV, que abre no Excel.",
    "As leituras ficam só neste PC e começam a ser guardadas a partir desta versão.",
  ],
  "0.17.0": [
    "Jogos: veja os programas abertos e quanto cada um usa. Dá para adicionar um jogo pelo arquivo dele.",
    "Cada jogo tem os seus ajustes: overlay, gravar quando abrir, tempo de cada gravação e aviso de calor.",
    "Ctrl + Alt + F11 guarda os números numa imagem, sem a tela do jogo.",
    "Os atalhos podem ficar ligados só com um jogo aberto.",
  ],
  "0.16.0": [
    "Jogos: abra uma gravação e veja as curvas de FPS, tempo por quadro, temperatura e uso.",
    "Compare duas gravações do mesmo jogo, lado a lado. Diferença pequena aparece como quase igual.",
    "Anote o que mudou em cada gravação e salve tudo num arquivo CSV, se quiser.",
    "A IA conectada também pode ver as suas partidas, sem mudar nada.",
  ],
  "0.15.0": [
    "Testar FPS no jogo mostra o que mudou, o consumo da placa e, quando dá para saber, se é ela que segura o FPS.",
    "O limite de energia e o teto de clock da placa também entram nesse teste.",
    "Modo Jogo: veja quais programas mais usaram o processador durante o jogo.",
    "Meu PC avisa quando a memória RAM está abaixo da velocidade que ela anuncia.",
  ],
  "0.14.0": [
    "Placa NVIDIA: agora dá para baixar o limite de energia e pôr um teto de clock, em Otimizações, Avançado.",
    "Menos calor, consumo e barulho. Em jogo pesado, pode perder um pouco de desempenho.",
    "Dá para desfazer quando quiser, e a placa volta ao de fábrica ao reiniciar o PC.",
    "Clock a mais e ventoinha continuam desligados até o teste numa placa de verdade.",
  ],
  "0.13.0": [
    "Clock a mais e ventoinha da placa NVIDIA ficaram prontos, mas continuam desligados até o teste numa placa de verdade.",
    "Nada muda nas suas telas por enquanto.",
  ],
  "0.12.0": [
    "Overlay dentro do jogo agora também em DirectX 12 e Vulkan, de 64 bits.",
    "Continua experimental e desligado. Você liga jogo por jogo, e ele recusa jogos com anti-cheat.",
    "Se não der certo por dentro, o painel vai para cima da janela do jogo.",
    "Esses dois ainda não foram testados em jogos reais. Viu algo estranho? Conte para a gente.",
  ],
  "0.11.0": [
    "A IA conectada pode montar um plano com os ajustes do Coolhead e dizer o porquê de cada um.",
    "Nada muda sem o seu clique. Tire o que não quiser, veja antes e depois e aplique, ou recuse.",
    "Antes de mudar, o Coolhead cria um ponto de restauração. Cada ajuste tem Desfazer.",
    "Para usar: Ajustes, Conectar IA.",
  ],
  "0.10.0": [
    "Placa-mãe: ventoinhas, temperaturas e 3,3 V, nos computadores de mesa com um chip que o Coolhead conhece.",
    "Processador Intel: temperatura e consumo.",
    "As duas leituras ainda não foram testadas em peças reais. Achou um número estranho? Conte para a gente.",
    "Para ligar, aceite o pedido do Windows uma vez.",
  ],
  "0.9.0": [
    "Placas AMD e Intel: temperatura, uso, memória, velocidade e consumo, quando o driver informa.",
    "Essa leitura ainda não foi testada numa placa AMD ou Intel real.",
    "Mais de uma placa de vídeo? Escolha a principal em Meu PC.",
    "Giro da ventoinha da placa em RPM. O que o seu PC não tem não aparece mais.",
  ],
  "0.8.0": [
    "Minimizar guarda o Coolhead perto do relógio, e ele continua lendo tudo.",
    "Clique no ícone para abrir. Com o botão direito: overlay e Sair.",
    "O X continua fechando de verdade.",
    "Um botão só para ligar ou atualizar a leitura do PC.",
  ],
  "0.7.2": [
    "Testar FPS no jogo: é o novo nome de Testar antes e depois, que mede de verdade.",
    "Ver antes e depois é só a prévia: mostra como fica, sem mudar nada.",
    "Marque ajustes em vários grupos e aplique tudo de uma vez.",
    "Conectar IA: um só botão para ligar e uma só chave para desligar.",
  ],
  "0.7.1": [
    "Conectar IA: um só botão para ligar e uma só chave para desligar.",
    "Marque ajustes em vários grupos e aplique tudo de uma vez.",
    "Ver antes e depois: um botão mostra como fica, sem mudar nada.",
    "Privacidade e entrega de atualizações agora mudam aqui mesmo, com Desfazer.",
  ],
  "0.7.0": [
    "Marque ajustes em vários grupos e aplique tudo de uma vez.",
    "Ver antes e depois: um botão mostra como fica, sem mudar nada.",
    "Privacidade e entrega de atualizações agora mudam aqui mesmo, com Desfazer.",
    "Inicialização: os programas de todas as contas também ligam e desligam aqui.",
  ],
  "0.6.1": [
    "O Coolhead pede a permissão do Windows logo ao abrir, para ler tudo.",
    "FPS, discos e temperatura do processador ligam sozinhos depois disso.",
    "Se você recusar, ele abre do mesmo jeito, com o que funciona sem ela.",
    "As boas-vindas agora entram no app sozinhas.",
  ],
  "0.6.0": [
    "Modo Jogo: prepara o PC quando o jogo abre e desfaz quando ele fecha.",
    "Você escolhe em quais jogos ele liga e quais programas ele fecha.",
    "Testar antes e depois: veja no seu jogo se um ajuste fez diferença.",
    "Correção: Gravação em segundo plano sumia dos ajustes depois de 5 minutos.",
  ],
  "0.5.0": [
    "Inicialização: escolha o que abre junto com o Windows.",
    "Limpeza: apaga arquivos temporários parados há mais de 7 dias.",
    "Cinco ajustes novos do Windows, todos com Desfazer.",
    "Privacidade e Widgets: um botão leva até a tela certa do Windows.",
  ],
  "0.4.0": [
    "FPS sem abrir o Coolhead como administrador.",
    "Temperatura e saúde dos discos, em Avançado e em Meu PC.",
    "FPS e discos também em PCs com processador Intel.",
    "Ao desinstalar, dá para desfazer os ajustes.",
  ],
  "0.3.0": [
    "Aba Otimizações: quatro ajustes do Windows para jogos.",
    "Antes de mudar, o Coolhead cria um ponto de restauração.",
    "O que mudou mostra o valor de antes, com Desfazer.",
  ],
  "0.2.1": ["O Coolhead agora se atualiza sozinho.", "A opção de sons saiu dos Ajustes."],
  "0.2.0": [
    "Tela Jogos, com o resumo e os recordes de cada partida.",
    "Grave um trecho do jogo e marque momentos pelo teclado.",
    "Testes de processador, placa, memória e disco.",
    "Overlay em qualquer janela, com estilo novo.",
  ],
};

/** A lista desta versão, uma vez só. Quem acabou de instalar não tem o que comparar. */
export function useNews(version: string, firstTime: boolean) {
  const [items, setItems] = useState<string[] | null>(null);
  const seen = () => localStorage.setItem(SEEN_KEY, version);
  useEffect(() => {
    if (!version) return;
    if (DEMO) setItems(NEWS[new URLSearchParams(location.search).get("novidades") ?? ""] ?? null);
    else if (firstTime || !NEWS[version]) seen();
    else if (localStorage.getItem(SEEN_KEY) !== version) setItems(NEWS[version]);
  }, [version]);
  const close = () => {
    seen();
    setItems(null);
  };
  return { items, close };
}

export function NewsCard({ version, items, close }: { version: string; items: string[]; close: () => void }) {
  return (
    <section className="news-card" aria-labelledby="novidades">
      <h2 id="novidades">
        <Cunha size={26} mouth="open" />
        Novo no {version}
      </h2>
      <ol>
        {items.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ol>
      <button type="button" className="button" onClick={close}>
        Fechar
      </button>
    </section>
  );
}
