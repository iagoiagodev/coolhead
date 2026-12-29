// Overlay: espelho de app/src-tauri/src/panel.rs e as contas das telas dele.
import type { IconName } from "./parts";

export const STYLES = [
  { id: "line", name: "Linha", level: "Simples" },
  { id: "compact", name: "Compacto", level: "Simples" },
  { id: "text", name: "Só números", level: "Simples" },
  { id: "full", name: "Completo", level: "Avançado" },
  { id: "bar", name: "Barra", level: "Avançado" },
] as const;
export type PanelStyle = (typeof STYLES)[number]["id"];

export const POSITIONS = [
  { id: "top_left", name: "Em cima, à esquerda" },
  { id: "top_center", name: "Em cima, no meio" },
  { id: "top_right", name: "Em cima, à direita" },
  { id: "bottom_left", name: "Embaixo, à esquerda" },
  { id: "bottom_center", name: "Embaixo, no meio" },
  { id: "bottom_right", name: "Embaixo, à direita" },
] as const;

export type Metric =
  | "fps"
  | "average"
  | "low_1"
  | "low_01"
  | "frame_time"
  | `${"cpu" | "gpu"}_${"temperature" | "usage" | "clock" | "power"}`
  | "vram"
  | "memory";

export interface PanelConfig {
  style: PanelStyle;
  position: (typeof POSITIONS)[number]["id"];
  scale_pct: number;
  opacity_pct: number;
  accent: string;
  items: Record<PanelStyle, Metric[]>;
  fahrenheit: boolean;
  /** A Cunha no lugar da palavra FPS. */
  mark: boolean;
}

/** Textos prontos. `null` é o que a pessoa escolheu não ver. */
export interface PanelView {
  style: PanelStyle;
  outline: boolean;
  fahrenheit: boolean;
  fps: string | null;
  frame_time: string | null;
  averages: { label: string; value: string }[];
  parts: {
    label: string;
    temperature: string | null;
    hot: boolean;
    usage: string | null;
    clock: string | null;
    power: string | null;
  }[];
  memories: { label: string; value: string; used: number | null }[];
  /** Aviso curto, como "Gravando 2:14" ou "Zerado". */
  note?: { text: string; recording: boolean; quiet: boolean } | null;
  mark?: boolean;
}

export type Situation =
  | "off"
  | "no_games"
  | "waiting"
  | "opening"
  | "showing"
  | "protected"
  | "pc_protected"
  | "no_graphics"
  | "bits32"
  | "only_above"
  | "failed";

export interface PanelStatus {
  situation: Situation;
  game: string | null;
  path: string | null;
}

export interface PanelGame {
  path: string;
  name: string;
  on: boolean;
  protected: boolean;
  game: boolean;
}

export interface OpenWindow {
  id: number;
  name: string;
  title: string;
  game: boolean;
  protected: boolean;
  chosen: boolean;
}

export type HotkeyAction =
  | "toggle_panel"
  | "panel_style"
  | "reset_stats"
  | "pick_window"
  | "toggle_recording"
  | "mark"
  | "save_numbers";
export interface Hotkey {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  key: number;
}
export type HotkeyState = "active" | "taken" | "not_allowed" | { repeated: HotkeyAction };

export interface PanelInfo {
  on: boolean;
  config: PanelConfig;
  view: PanelView;
  status: PanelStatus;
  reset_seconds: number | null;
  hotkeys: { action: HotkeyAction; hotkey: Hotkey | null; state: HotkeyState | null }[];
  /** Fora do jogo, só o atalho da janela continua ligado. */
  hotkeys_in_game: boolean;
  /** Janela escolhida para o overlay, até ela fechar. */
  window: { name: string; from_game: boolean; no_fps: "needs_permission" | "no_frames" | "failed" | null } | null;
}

interface Notice {
  icon?: IconName;
  tone?: "ok" | "atencao";
  text: string;
}

/** Linha embaixo do título. */
export function notice({ situation, game }: PanelStatus): Notice {
  const name = game ?? "este jogo";
  switch (situation) {
    case "off":
      return {
        text: game
          ? `Escondido em ${game}. As contas continuam`
          : "Os números que aparecem por cima do jogo",
      };
    case "no_games":
      return { icon: "semleitura", text: "Escolha um jogo na parte Jogos" };
    case "waiting":
      return { icon: "semleitura", text: "Nenhum jogo aberto" };
    case "opening":
      return { icon: "semleitura", text: `Entrando em ${name}...` };
    case "showing":
      return { icon: "ok", tone: "ok", text: `Aparecendo em ${name}` };
    case "protected":
      return {
        icon: "escudo",
        tone: "atencao",
        text: `${name} tem anti-cheat. O overlay não liga nele`,
      };
    case "pc_protected":
      return {
        icon: "escudo",
        tone: "atencao",
        text: `Há um anti-cheat ativo no PC. O overlay não liga em ${name}`,
      };
    case "no_graphics":
      return {
        icon: "semleitura",
        tone: "atencao",
        text: `${name} não usa DirectX 11, DirectX 12 nem Vulkan. O overlay vai por cima da janela`,
      };
    case "bits32":
      return {
        icon: "semleitura",
        tone: "atencao",
        text: `${name} é um jogo de 32 bits. O overlay vai por cima da janela`,
      };
    case "only_above":
      return { icon: "semleitura", text: `Em ${name}, o overlay vai por cima da janela` };
    case "failed":
      return { icon: "atencao", tone: "atencao", text: `O overlay não abriu em ${name}` };
  }
}

const NO_FPS = {
  needs_permission: "Para ver o FPS, ligue a leitura em Avançado, no Início",
  no_frames: "Este app não mostra o FPS",
  failed: "O medidor de FPS não abriu",
};

/** Linha embaixo do nome da janela escolhida. */
export function windowNotice(window: NonNullable<PanelInfo["window"]>, on: boolean): Notice {
  if (!on) return { text: "Escondido. As contas continuam" };
  return { icon: "ok", tone: "ok", text: "Até fechar a janela" };
}

/** Por que o overlay da janela está com um traço no lugar do FPS. */
export function noFps(window: PanelInfo["window"]): string | null {
  return window?.no_fps ? NO_FPS[window.no_fps] : null;
}

/** Linha embaixo do nome, na lista de jogos. */
export function gameNotice(game: PanelGame, status: PanelStatus, window: PanelInfo["window"] = null): Notice {
  if (game.protected) return { icon: "escudo", tone: "atencao", text: "Tem anti-cheat" };
  if (!game.on) return { text: "Desligado" };
  const now: Partial<Record<Situation, Notice>> = {
    showing: {
      icon: "ok",
      tone: "ok",
      text: window?.from_game ? "Por cima do jogo. Deixe ele em janela" : "Aparecendo agora",
    },
    opening: { text: "Entrando..." },
    protected: { icon: "escudo", tone: "atencao", text: "Tem anti-cheat" },
    pc_protected: { icon: "escudo", tone: "atencao", text: "Anti-cheat ativo no PC" },
    no_graphics: { icon: "semleitura", tone: "atencao", text: "Sem DirectX 11, 12 ou Vulkan" },
    bits32: { icon: "semleitura", tone: "atencao", text: "É um jogo de 32 bits" },
    only_above: { text: "Só por cima da janela" },
    failed: { icon: "atencao", tone: "atencao", text: "Não abriu" },
  };
  return (status.path === game.path && now[status.situation]) || { text: "Ligado" };
}

/** Liga ou desliga leituras só no estilo escolhido. */
export function withMetric(config: PanelConfig, metric: Metric, on: boolean): PanelConfig {
  const others = config.items[config.style].filter((other) => other !== metric);
  return {
    ...config,
    items: { ...config.items, [config.style]: on ? [...others, metric] : others },
  };
}

/** Pelo código da tecla no Windows. As letras e os símbolos do teclado vêm de `layout`. */
const KEYS: Record<number, string> = {
  3: "Pause",
  8: "Backspace",
  9: "Tab",
  12: "Num 5",
  13: "Enter",
  19: "Pause",
  20: "Caps Lock",
  32: "Espaço",
  33: "Page Up",
  34: "Page Down",
  35: "End",
  36: "Home",
  37: "Seta para a esquerda",
  38: "Seta para cima",
  39: "Seta para a direita",
  40: "Seta para baixo",
  44: "Print Screen",
  45: "Insert",
  46: "Delete",
  106: "Num *",
  107: "Num +",
  109: "Num -",
  110: "Num ,",
  111: "Num /",
  95: "Suspender",
  144: "Num Lock",
  145: "Scroll Lock",
  166: "Voltar página",
  167: "Avançar página",
  168: "Atualizar página",
  169: "Parar página",
  170: "Pesquisar",
  171: "Favoritos",
  172: "Página inicial",
  173: "Mudo",
  174: "Volume -",
  175: "Volume +",
  176: "Próxima faixa",
  177: "Faixa anterior",
  178: "Parar música",
  179: "Tocar ou pausar",
  180: "E-mail",
  181: "Player de música",
  182: "Meu computador",
  183: "Calculadora",
  // Sem Shift a tecla é "=", mas todo mundo a chama de "+".
  187: "+",
  189: "-",
  194: "Num .",
};

/** Teclado brasileiro, até o app dizer qual é o do PC. */
let layout: Record<number, string> = {
  186: "Ç",
  188: ",",
  190: ".",
  191: ";",
  192: "'",
  193: "/",
  219: "´",
  220: "]",
  221: "[",
  222: "~",
  226: "\\",
};

export function setLayout(names: Record<number, string>) {
  layout = names;
}

function keyName(key: number): string {
  if (key >= 112 && key <= 135) return `F${key - 111}`;
  if (key >= 96 && key <= 105) return `Num ${key - 96}`;
  if ((key >= 48 && key <= 57) || (key >= 65 && key <= 90)) return String.fromCharCode(key);
  return KEYS[key] ?? layout[key] ?? `Tecla ${key}`;
}

export function hotkeyNames(hotkey: Hotkey): string[] {
  return [
    ...(hotkey.ctrl ? ["Ctrl"] : []),
    ...(hotkey.alt ? ["Alt"] : []),
    ...(hotkey.shift ? ["Shift"] : []),
    keyName(hotkey.key),
  ];
}

/** `null` enquanto só Ctrl, Alt, Shift ou Windows estão apertadas. */
export function pressedHotkey(
  event: Pick<KeyboardEvent, "ctrlKey" | "altKey" | "shiftKey" | "keyCode">,
): Hotkey | null {
  if ([0, 16, 17, 18, 91, 92, 93, 229].includes(event.keyCode)) return null;
  return {
    ctrl: event.ctrlKey,
    alt: event.altKey,
    shift: event.shiftKey,
    key: event.keyCode,
  };
}
