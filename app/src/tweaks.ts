// Textos e contas da tela Otimizações. O Rust manda só os valores.
import { when } from "./bench.ts";
import type { WindowsPage } from "./maintenance";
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
  | { kind: "refused" | "protection_off" | "no_restore" | "no_point" | "card_refused" | "network_refused" | "failed" }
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
}
export const TEXTS: Record<TweakId, Text> = {
  "modo-jogo": {
    name: "Ligar o Modo de Jogo do Windows",
    about: "O Windows dá prioridade ao jogo aberto",
    short: "Modo de Jogo do Windows",
    expect: "Pode não mudar nada se o PC já está livre",
  },
  gravacao: {
    name: "Desligar a gravação em segundo plano",
    about: "O Xbox Game Bar para de gravar sem você pedir",
    short: "Gravação em segundo plano",
    expect: "Não dá mais para salvar o que já passou",
    warns: true,
    words: ["Ligada", "Desligada"],
  },
  mouse: {
    name: "Desligar a aceleração do mouse",
    about: "O cursor anda igual com a mão rápida ou devagar",
    short: "Aceleração do mouse",
    expect: "A mira muda. Leva uns dias para acostumar",
    words: ["Ligada", "Desligada"],
  },
  janela: {
    name: "Otimizar jogos em janela",
    about: "Menos atraso em jogos DirectX 10 e 11",
    short: "Otimização de jogos em janela",
    expect: "Feche e abra o jogo depois",
    words: ["Ligada", "Desligada"],
  },
  recomendacoes: {
    name: "Tirar recomendações do menu Iniciar",
    about: "Dicas, atalhos e aplicativos sugeridos somem do menu",
    short: "Recomendações no menu Iniciar",
    expect: "Pode esconder também os arquivos recentes",
    words: ["Ligadas", "Desligadas"],
  },
  extensoes: {
    name: "Mostrar o final do nome dos arquivos",
    about: "Você vê se é .pdf ou .exe antes de abrir",
    short: "Final do nome dos arquivos",
    expect: "Ao renomear, não apague o final",
    words: ["Escondido", "À mostra"],
  },
  "finalizar-tarefa": {
    name: "Finalizar tarefa pela barra",
    about: "Botão direito no programa da barra para fechar o que travou",
    short: "Finalizar tarefa na barra",
    expect: "Fecha na hora, sem salvar nada",
  },
  animacoes: {
    name: "Desligar as animações do Windows",
    about: "Janelas e menus aparecem sem efeito",
    short: "Animações do Windows",
    expect: "Parece mais rápido, mas não muda o jogo",
    words: ["Ligadas", "Desligadas"],
  },
  ipv4: {
    name: "Preferir o endereço IPv4",
    about: "O Windows tenta primeiro o tipo de endereço mais antigo",
    short: "Preferência de endereço",
    expect: "Só ajuda se o IPv6 da sua internet falha. Precisa reiniciar",
    restart: true,
  },
  "placa-energia": {
    name: "Limite de energia da placa",
    about: "Menos calor e consumo",
    short: "Limite de energia da placa",
    expect: "Pode perder FPS. Vale até reiniciar o PC",
    warns: true,
  },
  "placa-clock": {
    name: "Teto de clock da placa",
    about: "A placa não passa desta velocidade",
    short: "Teto de clock da placa",
    expect: "Pode perder FPS. Vale até reiniciar o PC",
    warns: true,
  },
};

/** O que o Windows Home só deixa mudar nas Configurações dele. O Coolhead leva até a tela certa. */
export interface WindowsSetting {
  page: WindowsPage;
  name: string;
  about: string;
  expect: string;
  warns?: true;
}
const DELIVERY: WindowsSetting = {
  page: "delivery",
  name: "Não enviar atualizações para outros PCs",
  about: "Na tela que abre: Permitir downloads de outros dispositivos",
  expect: "Sobra internet para o jogo quando você está online",
};
const PRIVACY: WindowsSetting[] = [
  {
    page: "diagnostics",
    name: "Enviar só os dados de diagnóstico exigidos",
    about: "Na tela que abre: Enviar dados de diagnóstico opcionais",
    expect: "A Microsoft recebe menos sobre o uso do PC",
  },
  {
    page: "activity",
    name: "Não guardar o histórico de atividades",
    about: "Na tela que abre: Armazenar meu histórico de atividades",
    expect: "O Windows para de anotar o que você abriu",
  },
  {
    page: "location",
    name: "Desligar a localização",
    about: "Na tela que abre: Serviços de localização",
    expect: "Mapas e clima deixam de saber onde você está",
    warns: true,
  },
  {
    page: "advertising",
    name: "Desligar o código de anúncios",
    about: "Na tela que abre: identificação de anúncio",
    expect: "Os anúncios continuam, só ficam menos pessoais",
  },
];
const WIDGETS: WindowsSetting = {
  page: "taskbar",
  name: "Tirar os Widgets da barra",
  about: "Na tela que abre: Widgets",
  expect: "Clima e notícias somem da barra",
};
const GRAPHICS: WindowsSetting[] = [
  {
    page: "graphics",
    name: "Deixar a placa organizar a própria fila",
    about: "Na tela que abre: agendamento de GPU por hardware",
    expect: "Precisa reiniciar. Pode não mudar nada",
    warns: true,
  },
  {
    page: "graphics",
    name: "Usar sempre a placa de vídeo dedicada",
    about: "Na tela que abre: escolha o jogo e Alto desempenho",
    expect: "Em notebook, a bateria acaba antes",
  },
];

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
type Place = [Group, TweakId[], WindowsSetting[]];
const LISTS: Record<Level, Place[]> = {
  recomendado: [
    ["jogos", ["modo-jogo", "gravacao", "mouse", "janela"], []],
    ["desempenho", [], [DELIVERY]],
    ["privacidade", [], PRIVACY],
    ["menu", ["recomendacoes", "extensoes", "finalizar-tarefa"], [WIDGETS]],
  ],
  avancado: [
    ["jogos", [], GRAPHICS],
    ["desempenho", ["animacoes"], []],
    ["rede", ["ipv4"], []],
    ["placa", ["placa-energia", "placa-clock"], []],
  ],
};

/** Os grupos de um nível. Ajuste que não existe neste PC não aparece. */
export const groupsOf = (level: Level, items: TweakStatus[]) =>
  LISTS[level]
    .map(([id, tweaks, settings]) => ({
      id,
      name: NAMES[id][0],
      icon: NAMES[id][1],
      items: tweaks.flatMap((tweak) => items.filter((item) => item.tweak === tweak)),
      settings,
    }))
    .filter(({ items, settings }) => items.length + settings.length);

/** O bit que faz o Windows tentar o IPv4 primeiro. */
const IPV4_FIRST = 0x20;

/** O valor como a pessoa lê. */
export function valueText(tweak: TweakId, value: TweakValue): string {
  if (tweak === "ipv4") {
    const first = typeof value === "object" && "number" in value && value.number & IPV4_FIRST;
    return first ? "IPv4 primeiro" : "Padrão do Windows";
  }
  if (value === "missing") return tweak === "placa-clock" ? "Sem teto" : "Padrão do Windows";
  const on = "mouse" in value ? value.mouse[2] : value.number;
  if (tweak === "placa-energia") return `${Math.round(on / 1000)} W`;
  if (tweak === "placa-clock") return `${on.toLocaleString("pt-BR")} MHz`;
  return (TEXTS[tweak].words ?? ["Ligado", "Desligado"])[on ? 0 : 1];
}

/** O valor que o ajuste põe. Os da placa vêm da escolha da pessoa. */
export function target(tweak: TweakId, chosen?: number): TweakValue {
  if (tweak === "mouse") return { mouse: [0, 0, 0] };
  if (tweak === "ipv4") return { number: IPV4_FIRST };
  if (["gravacao", "recomendacoes", "extensoes", "animacoes"].includes(tweak)) return { number: 0 };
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

/** Já estava assim antes do Coolhead: não há o que ligar. */
export function already(info: TweaksInfo, status: TweakStatus): boolean {
  const { tweak, now, on } = status;
  if (on) return false;
  if (tweak === "placa-clock") return now !== "missing";
  if (tweak === "placa-energia") return !cardRange(info, status);
  return valueText(tweak, now) === valueText(tweak, target(tweak));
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
    network_refused: "O Windows não aceitou a preferência de endereço. Nada mudou.",
    card_refused: "A placa de vídeo não aceitou o ajuste. Nada mudou.",
    failed: "O programa de ajustes não terminou. Confira a lista antes de tentar de novo.",
  }[outcome.kind];
}
