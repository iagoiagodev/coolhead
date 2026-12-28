// Textos e contas da tela Otimizações. O Rust manda só os valores.
import { when } from "./bench.ts";
import type { IconName } from "./parts";

export type TweakId =
  | "modo-jogo"
  | "gravacao"
  | "mouse"
  | "janela"
  | "recomendacoes"
  | "extensoes"
  | "finalizar-tarefa"
  | "animacoes"
  | "ipv4"
  | "entrega"
  | "diagnostico"
  | "atividades"
  | "localizacao"
  | "anuncios"
  | "widgets"
  | "placa-energia"
  | "placa-clock";
export type TweakValue = "missing" | { number: number } | { mouse: [number, number, number] };

export interface TweakStatus {
  tweak: TweakId;
  now: TweakValue;
  on: boolean;
  /** Outro programa mudou depois do Coolhead. */
  changed: boolean;
}
export interface Entry {
  tweak: TweakId;
  before: TweakValue;
  after: TweakValue;
  at: number;
  state: "pending" | "on" | "undone" | "ended";
  until: number | null;
}
interface Range {
  min: number;
  max: number;
  step: number;
  suggested: number;
}
export interface TweaksInfo {
  items: TweakStatus[];
  entries: Entry[];
  restore_point: number | null;
  card: { name: string | null; power: Range | null; clock: Range | null } | null;
  recovered: boolean;
}
export type Outcome =
  | { kind: "done"; failed: TweakId[] }
  | { kind: "refused" | "protection_off" | "no_restore" | "no_point" | "card_refused" | "failed" }
  | { kind: "changed"; tweaks: TweakId[] };

interface Text {
  /** Na lista. */
  name: string;
  about: string;
  /** Na confirmação. */
  short: string;
  expect: string;
  warns?: true;
  /** Como se lê o 1 e o 0. Sem isto, "Ligado" e "Desligado". */
  words?: [string, string];
  /** Só vale depois de reiniciar o PC. */
  restart?: true;
  /** Na prévia: como é sem o ajuste e com ele, no uso. */
  effect: [string, string];
  /** É uma política do Windows: enquanto vale, a opção igual nas Configurações fica travada. */
  locks?: true;
}
export const TEXTS: Record<TweakId, Text> = {
  "modo-jogo": {
    name: "Ligar o Modo de Jogo do Windows",
    about: "O Windows dá prioridade ao jogo aberto",
    short: "Modo de Jogo do Windows",
    expect: "Pode não mudar nada se o PC já está livre",
    effect: ["O Windows não dá prioridade ao jogo", "O jogo aberto passa na frente do resto"],
  },
  gravacao: {
    name: "Desligar a gravação em segundo plano",
    about: "O Xbox Game Bar para de gravar sem você pedir",
    short: "Gravação em segundo plano",
    expect: "Não dá mais para salvar o que já passou",
    warns: true,
    words: ["Ligada", "Desligada"],
    effect: ["O Game Bar grava enquanto você joga", "Só grava quando você mandar"],
  },
  mouse: {
    name: "Desligar a aceleração do mouse",
    about: "O cursor anda igual com a mão rápida ou devagar",
    short: "Aceleração do mouse",
    expect: "A mira muda. Leva uns dias para acostumar",
    words: ["Ligada", "Desligada"],
    effect: ["Com a mão rápida, o cursor anda mais", "O mesmo movimento anda sempre a mesma distância"],
  },
  janela: {
    name: "Otimizar jogos em janela",
    about: "Menos atraso em jogos DirectX 10 e 11",
    short: "Otimização de jogos em janela",
    expect: "Feche e abra o jogo depois",
    words: ["Ligada", "Desligada"],
    effect: ["Jogos em janela podem usar o jeito antigo de mostrar a imagem", "Usam o jeito novo, com menos atraso"],
  },
  recomendacoes: {
    name: "Tirar recomendações do menu Iniciar",
    about: "Dicas, atalhos e aplicativos sugeridos somem do menu",
    short: "Recomendações no menu Iniciar",
    expect: "Pode esconder também os arquivos recentes",
    words: ["Ligadas", "Desligadas"],
    effect: ["O menu Iniciar mostra sugestões e recentes", "As recomendações saem do menu"],
  },
  extensoes: {
    name: "Mostrar o final do nome dos arquivos",
    about: "Você vê se é .pdf ou .exe antes de abrir",
    short: "Final do nome dos arquivos",
    expect: "Ao renomear, não apague o final",
    words: ["Escondido", "À mostra"],
    effect: ["Dois arquivos com o mesmo nome parecem iguais", "O final do nome diz o que cada um é"],
  },
  "finalizar-tarefa": {
    name: "Finalizar tarefa pela barra",
    about: "Botão direito no programa da barra para fechar o que travou",
    short: "Finalizar tarefa na barra",
    expect: "Fecha na hora, sem salvar nada",
    effect: ["Para fechar o que travou, só pelo Gerenciador de Tarefas", "O botão direito na barra já fecha"],
  },
  animacoes: {
    name: "Desligar as animações do Windows",
    about: "Janelas e menus aparecem sem efeito",
    short: "Animações do Windows",
    expect: "Parece mais rápido, mas não muda o jogo",
    words: ["Ligadas", "Desligadas"],
    effect: ["A janela abre crescendo", "A janela aparece pronta"],
  },
  ipv4: {
    name: "Preferir o endereço IPv4",
    about: "O Windows tenta primeiro o tipo de endereço mais antigo",
    short: "Preferência de endereço",
    expect: "Só ajuda se o IPv6 da sua internet falha. Precisa reiniciar",
    restart: true,
    effect: ["O Windows tenta primeiro o endereço mais novo, o IPv6", "Tenta primeiro o IPv4. O IPv6 continua ligado"],
  },
  entrega: {
    name: "Não enviar atualizações para outros PCs",
    about: "As atualizações continuam, só que vindas direto da Microsoft",
    short: "Atualizações para outros PCs",
    expect: "Sua internet não é usada para enviar aos outros",
    words: ["Compartilha", "Não compartilha"],
    effect: ["O PC pode enviar partes das atualizações para outros PCs", "Só baixa da Microsoft. As atualizações continuam chegando"],
    locks: true,
  },
  diagnostico: {
    name: "Enviar só os dados de diagnóstico exigidos",
    about: "Os dados opcionais deixam de ir para a Microsoft",
    short: "Dados de diagnóstico",
    expect: "A Microsoft recebe menos sobre o uso do PC",
    effect: ["O Windows pode enviar também os dados opcionais", "Envia só os que o Windows exige"],
    locks: true,
  },
  atividades: {
    name: "Não guardar o histórico de atividades",
    about: "O Windows para de anotar o que você abriu",
    short: "Histórico de atividades",
    expect: "Vale para todas as contas do PC",
    words: ["Guarda", "Não guarda"],
    effect: ["O Windows pode anotar os programas e arquivos que você abre", "Para de anotar"],
    locks: true,
  },
  localizacao: {
    name: "Desligar a localização",
    about: "Vale para todos os aplicativos e contas do PC",
    short: "Localização",
    expect: "Mapas e clima deixam de saber onde você está",
    warns: true,
    words: ["Sua escolha no Windows", "Desligada"],
    effect: ["Os aplicativos que você deixou sabem onde você está", "Nenhum aplicativo recebe a localização"],
    locks: true,
  },
  anuncios: {
    name: "Desligar o código de anúncios",
    about: "Os aplicativos deixam de usar um código seu nos anúncios",
    short: "Código de anúncios",
    expect: "Os anúncios continuam, só ficam menos pessoais",
    words: ["Sua escolha no Windows", "Desligado"],
    effect: ["Os aplicativos podem usar um código seu para escolher anúncios", "Os anúncios continuam, sem esse código"],
    locks: true,
  },
  widgets: {
    name: "Tirar os Widgets da barra",
    about: "O botão de clima e notícias e o painel dele somem",
    short: "Widgets",
    expect: "O painel não abre mais. Se o botão ficar, saia e entre no Windows",
    warns: true,
    words: ["Liberados", "Desligados"],
    effect: ["Clima e notícias ficam na barra, se o botão estiver ligado", "O botão some e o painel não abre"],
    locks: true,
  },
  "placa-energia": {
    name: "Limite de energia da placa",
    about: "Menos calor e consumo",
    short: "Limite de energia da placa",
    expect: "Pode perder FPS. Vale até reiniciar o PC",
    warns: true,
    effect: ["A placa gasta até o limite de agora", "Gasta e esquenta menos. Em jogo pesado, pode perder FPS"],
  },
  "placa-clock": {
    name: "Teto de clock da placa",
    about: "A placa não passa desta velocidade",
    short: "Teto de clock da placa",
    expect: "Pode perder FPS. Vale até reiniciar o PC",
    warns: true,
    effect: ["A placa sobe até a velocidade que conseguir", "Não passa do teto. Em jogo pesado, pode perder FPS"],
  },
};

export type Level = "recomendado" | "avancado";
export type Group = "jogos" | "desempenho" | "privacidade" | "menu" | "rede" | "placa";
const NAMES: Record<Group, [string, IconName]> = {
  jogos: ["Jogos", "jogos"],
  desempenho: ["Desempenho", "testes"],
  privacidade: ["Privacidade", "escudo"],
  menu: ["Menu e barra", "app"],
  rede: ["Rede", "rede"],
  placa: ["Placa de vídeo", "gpu"],
};
const LISTS: Record<Level, [Group, TweakId[]][]> = {
  recomendado: [
    ["jogos", ["modo-jogo", "gravacao", "mouse", "janela"]],
    ["desempenho", ["entrega"]],
    ["privacidade", ["diagnostico", "atividades", "localizacao", "anuncios"]],
    ["menu", ["recomendacoes", "extensoes", "finalizar-tarefa", "widgets"]],
  ],
  avancado: [
    ["desempenho", ["animacoes"]],
    ["rede", ["ipv4"]],
    ["placa", ["placa-energia", "placa-clock"]],
  ],
};

/** Os grupos de um nível. Ajuste que não existe neste PC não aparece. */
export const groupsOf = (level: Level, items: TweakStatus[]) =>
  LISTS[level]
    .map(([id, tweaks]) => ({
      id,
      name: NAMES[id][0],
      icon: NAMES[id][1],
      items: tweaks.flatMap((tweak) => items.filter((item) => item.tweak === tweak)),
    }))
    .filter(({ items }) => items.length);

/** O que "Marcar recomendados" escolhe: nada do Avançado, nem o que tira algo de você. */
export const recommended = (info: TweaksInfo): TweakId[] =>
  groupsOf("recomendado", info.items)
    .flatMap(({ items }) => items)
    .filter((item) => !item.on && !already(info, item) && !TEXTS[item.tweak].warns)
    .map(({ tweak }) => tweak);

/** O bit que faz o Windows tentar o IPv4 primeiro. */
const IPV4_FIRST = 0x20;

/** O valor como a pessoa lê. */
export function valueText(tweak: TweakId, value: TweakValue): string {
  if (tweak === "ipv4") {
    const first = typeof value === "object" && "number" in value && value.number & IPV4_FIRST;
    return first ? "IPv4 primeiro" : "Padrão do Windows";
  }
  if (value === "missing" && TEXTS[tweak].locks) return "Sua escolha no Windows";
  if (value === "missing") return tweak === "placa-clock" ? "Sem teto" : "Padrão do Windows";
  const on = "mouse" in value ? value.mouse[2] : value.number;
  if (tweak === "placa-energia") return `${Math.round(on / 1000)} W`;
  if (tweak === "placa-clock") return `${on.toLocaleString("pt-BR")} MHz`;
  if (tweak === "entrega") return TEXTS[tweak].words![on === 0 || on === 99 ? 1 : 0];
  if (tweak === "diagnostico") return on > 1 ? "Também os opcionais" : "Só os exigidos";
  // Estas políticas dizem "desligar": o 1 desliga, e o 0 deixa com a pessoa.
  if (tweak === "localizacao" || tweak === "anuncios") return TEXTS[tweak].words![on ? 1 : 0];
  return (TEXTS[tweak].words ?? ["Ligado", "Desligado"])[on ? 0 : 1];
}

const ZEROS: TweakId[] = [
  "gravacao",
  "recomendacoes",
  "extensoes",
  "animacoes",
  "entrega",
  "atividades",
  "widgets",
];

/** O valor que o ajuste põe. Os da placa vêm da escolha da pessoa. */
export function target(tweak: TweakId, chosen?: number): TweakValue {
  if (tweak === "mouse") return { mouse: [0, 0, 0] };
  if (tweak === "ipv4") return { number: IPV4_FIRST };
  if (ZEROS.includes(tweak)) return { number: 0 };
  return { number: chosen ?? 1 };
}

/** O que dá para escolher na placa: sempre abaixo do valor de agora. `null` se não sobra nada. */
export function cardRange(info: TweaksInfo, { tweak, now }: TweakStatus): Range | null {
  if (!tweak.startsWith("placa")) return null;
  const range = tweak === "placa-energia" ? info.card?.power : info.card?.clock;
  if (!range) return null;
  if (now === "missing" || "mouse" in now) return range;
  const steps = Math.ceil((now.number - range.min) / range.step) - 1;
  const max = Math.min(range.max, range.min + steps * range.step);
  return steps < 0 ? null : { ...range, max, suggested: Math.min(max, range.suggested) };
}

/** Já está assim sem o Coolhead: não há o que ligar. */
export function already(info: TweaksInfo, status: TweakStatus): boolean {
  const { tweak, now, on } = status;
  if (on) return false;
  if (tweak === "placa-clock") return now !== "missing";
  if (tweak === "placa-energia") return !cardRange(info, status);
  return valueText(tweak, now) === valueText(tweak, target(tweak));
}

export interface Preview {
  /** Já está como o ajuste deixaria: só há um lado para mostrar. */
  same: boolean;
  /** Ligado pelo Coolhead: o depois é o agora. */
  on: boolean;
  before: TweakValue;
  after: TweakValue;
}
/** Os dois lados do "Ver antes e depois", com o valor de verdade do PC. */
export function preview(info: TweaksInfo, status: TweakStatus, chosen?: number | null): Preview {
  const { tweak, now, on } = status;
  const entry = info.entries.find((entry) => entry.tweak === tweak && entry.state === "on");
  if (on && entry) return { same: false, on, before: entry.before, after: now };
  const value = chosen ?? cardRange(info, status)?.suggested;
  return { same: already(info, status), on, before: now, after: target(tweak, value) };
}

/** O que a pessoa percebe com este valor. */
export function effectText(tweak: TweakId, value: TweakValue): string {
  if (tweak === "modo-jogo" && value === "missing") return "Vale o padrão do Windows, que pode já dar prioridade ao jogo";
  return TEXTS[tweak].effect[valueText(tweak, value) === valueText(tweak, target(tweak)) ? 1 : 0];
}

/** "1 ajuste", "2 ajustes" */
export const count = (total: number) => `${total} ${total === 1 ? "ajuste" : "ajustes"}`;

/** Com a hora também nos outros dias: "22 dez, 09:30". */
export function moment(at: number, today: Date): string {
  const day = when(at, today);
  if (day.includes(":")) return day;
  const time = new Date(at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  return `${day}, ${time}`;
}

export function undoneText(until: number, today: Date): string {
  const at = moment(until, today);
  return at.startsWith("hoje") ? `Desfeito ${at}` : `Desfeito em ${at}`;
}

export function endText({ tweak, state, until }: Entry, today: Date): string {
  if (state === "undone" && until != null) return undoneText(until, today);
  return tweak.startsWith("placa") ? "Acabou ao reiniciar o PC" : "Voltou fora do Coolhead";
}

/** O que dizer depois de aplicar ou desfazer. `null` quando deu tudo certo. */
export function problemText(outcome: Outcome, undoing: boolean): string | null {
  if (outcome.kind === "changed" || outcome.kind === "protection_off") return null;
  if (outcome.kind === "done") {
    if (!outcome.failed.length) return null;
    const names = outcome.failed.map((id) => TEXTS[id].short).join(", ");
    return undoing ? `Não consegui desfazer: ${names}.` : `O Windows não aceitou: ${names}. Ficou como estava.`;
  }
  if (undoing) return "Você não deu a permissão. O ajuste continua ligado.";
  return {
    refused: "Você não deu a permissão. Nada mudou.",
    no_restore: "Este Windows não tem ponto de restauração. Sem ele, o Coolhead não aplica ajustes.",
    no_point: "O Windows não criou o ponto de restauração. Nada mudou.",
    card_refused: "A placa de vídeo não aceitou o ajuste. Nada mudou.",
    failed: "O programa de ajustes não terminou. Confira a lista antes de tentar de novo.",
  }[outcome.kind];
}
