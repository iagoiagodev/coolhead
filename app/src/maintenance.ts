// Textos e contas da Inicialização e da Limpeza.

export interface StartupProgram {
  id: string;
  name: string;
  path: string | null;
  on: boolean;
  /** Vale para todas as contas: só o Windows muda. */
  shared: boolean;
  /** Só com o programa aberto. */
  memory_bytes: number | null;
}
export interface StartupChange {
  id: string;
  name: string;
  /** Como ficou. */
  on: boolean;
  at: number;
  until: number | null;
}
export interface StartupInfo {
  programs: StartupProgram[];
  changes: StartupChange[];
}

export type CleanGroup = "temp" | "reports";
export interface Found {
  group: CleanGroup;
  bytes: number;
  total: number;
  /** Os maiores primeiro, com o caminho e o tamanho. Pode vir cortado: `total` conta todos. */
  items: [string, number][];
}
export interface Cleaned {
  bytes: number;
  skipped: number;
}

export type WindowsPage =
  | "startup"
  | "delivery"
  | "diagnostics"
  | "activity"
  | "location"
  | "advertising"
  | "taskbar"
  | "graphics"
  | "notifications";

export const CLEAN_TEXTS: Record<CleanGroup, { name: string; about: string }> = {
  temp: { name: "Arquivos temporários", about: "Só os que ninguém usa há mais de 7 dias" },
  reports: {
    name: "Relatórios de erro do Windows",
    about: "Registros de programas que travaram, com mais de 7 dias",
  },
};

const MB = 1024 ** 2;
const GB = 1024 ** 3;

/** "3,1 GB", "240 MB" */
export function sizeText(bytes: number): string {
  if (bytes >= GB / 10) return `${(bytes / GB).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} GB`;
  if (bytes >= MB) return `${Math.round(bytes / MB)} MB`;
  return bytes ? "Menos de 1 MB" : "0 MB";
}

/** "1 item", "2 itens" */
export const items = (total: number) => `${total.toLocaleString("pt-BR")} ${total === 1 ? "item" : "itens"}`;

const CLOUDS = /\\(onedrive|googledrivefs|dropbox|icloud\w*)\.exe$/i;
const DEVICES = /\\(lghub\w*|icue|steelseries\w*|razer[\w ]*|armoury\w*|wavelink|nahimic\w*)\.exe$/i;

/** O que acontece com ele desligado, e se merece atenção. */
export function startupHint(path: string | null): [string, boolean] {
  if (path && CLOUDS.test(path)) return ["Desligado, só copia os arquivos quando você abrir", true];
  if (path && DEVICES.test(path)) return ["Desligado, as configurações do aparelho podem não carregar", true];
  return ["Você ainda pode abrir quando quiser", false];
}

export function cleanedText({ bytes, skipped }: Cleaned): string {
  const freed = bytes ? `Pronto: ${sizeText(bytes)} a menos no disco.` : "Nada foi apagado.";
  if (!skipped) return freed;
  return `${freed} ${items(skipped)} ${skipped === 1 ? "ficou, porque está" : "ficaram, porque estão"} em uso ou ${skipped === 1 ? "mudou" : "mudaram"} agora.`;
}
