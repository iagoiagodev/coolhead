import { invoke, isTauri } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  setLayout,
  type Hotkey,
  type HotkeyAction,
  type HotkeyState,
  type OpenWindow,
  type PanelConfig,
  type PanelGame,
  type PanelInfo,
} from "./panel";
import { whileShown } from "./whileShown";

const DEMO = import.meta.env.DEV && !isTauri();

export type Panel = ReturnType<typeof usePanel>;

export function usePanel(fahrenheit: boolean) {
  const [info, setInfo] = useState<PanelInfo | null>(null);
  // Enquanto uma mudança está a caminho, o que chega ainda é o estado antigo.
  const pending = useRef(0);

  useEffect(() => {
    if (DEMO) {
      const situation = new URLSearchParams(location.search).get("overlay") ?? "showing";
      void import("./demo").then(({ demoPanel }) =>
        setInfo(demoPanel(situation as PanelInfo["status"]["situation"], fahrenheit)),
      );
      return;
    }
    const receive = (next: PanelInfo) => {
      if (pending.current === 0) setInfo(next);
    };
    const listener = whileShown<PanelInfo>("panel", receive);
    // Sem os nomes deste teclado, ficam os do brasileiro.
    void invoke<Record<number, string>>("key_names")
      .then(setLayout, () => {})
      .then(() => invoke<PanelInfo>("panel_info"))
      .then(receive);
    return () => void listener.then((stop) => stop());
  }, [DEMO && fahrenheit]);

  /** Mostra a mudança na hora e depois o que o app guardou. */
  const send = useCallback(
    async (
      command: string,
      args?: Record<string, unknown>,
      now?: (info: PanelInfo) => PanelInfo,
    ) => {
      if (now) setInfo((old) => old && now(old));
      if (DEMO) return;
      pending.current += 1;
      let next: PanelInfo | null = null;
      try {
        await invoke(command, args);
        next = await invoke<PanelInfo>("panel_info");
      } finally {
        pending.current -= 1;
        if (next && pending.current === 0) setInfo(next);
      }
    },
    [],
  );

  // Espera o app abrir: o painel usa a mesma unidade do resto.
  const ready = info != null;
  useEffect(() => {
    if (ready) void send("set_panel_fahrenheit", { fahrenheit });
  }, [ready, fahrenheit, send]);

  return {
    info,
    setOn: (on: boolean) => send("set_panel_on", { on }, (old) => ({ ...old, on })),
    configure: (part: Partial<PanelConfig>) => {
      if (!info) return;
      const config = { ...info.config, ...part };
      void send("set_panel", { config }, (old) => ({ ...old, config }));
      if (DEMO) {
        void import("./demo").then(({ demoView }) =>
          setInfo((old) => old && { ...old, view: demoView(config) }),
        );
      }
    },
    resetConfig: () => send("reset_panel_config"),
    resetStats: () =>
      send("reset_panel_stats", undefined, (old) => ({ ...old, reset_seconds: 0 })),
    retry: () => send("retry_panel"),
    resetHotkeys: () => send("reset_hotkeys"),
    setHotkeysInGame: (on: boolean) =>
      send("set_hotkeys_only_in_game", { on }, (old) => ({ ...old, hotkeys_in_game: on })),
    capture: (on: boolean) => send("capture_hotkeys", { on }),
    setGame: (game: PanelGame, on: boolean) =>
      send("set_panel_game", { path: game.path, name: game.name, on }),
    /** `false` quando a janela já fechou. */
    pickWindow: async (window: OpenWindow | null): Promise<boolean> => {
      if (DEMO) {
        setInfo((old) => {
          const { status } = old!;
          return {
            ...old!,
            window: window && { name: window.name, from_game: false, no_fps: window.game ? null : "no_frames" },
            status: { ...status, situation: window ? "showing" : "waiting", game: window?.name ?? null },
          };
        });
        return true;
      }
      const found = await invoke<boolean>("pick_window", { id: window?.id ?? null });
      setInfo(await invoke<PanelInfo>("panel_info"));
      return found;
    },
    setHotkey: async (
      action: HotkeyAction,
      hotkey: Hotkey,
      replace: boolean,
    ): Promise<HotkeyState> => {
      if (DEMO) return { repeated: "panel_style" };
      const state = await invoke<HotkeyState>("set_hotkey", { action, hotkey, replace });
      setInfo(await invoke<PanelInfo>("panel_info"));
      return state;
    },
  };
}

/** Lê a lista a cada 2 s, enquanto ela está na tela. */
function useList<T>(command: string, demo: () => Promise<T[]>) {
  const [list, setList] = useState<T[] | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (DEMO) {
      void demo().then(setList);
      return;
    }
    let timer = 0;
    let closed = false;
    const read = async () => {
      try {
        const next = await invoke<T[]>(command);
        if (!closed) setList(next);
        setFailed(false);
      } catch {
        setFailed(true);
      }
      if (!closed) timer = window.setTimeout(() => void read(), 2000);
    };
    void read();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, []);
  return { list, failed, setList };
}

/** Janelas abertas, com a que está na frente primeiro. */
export const useOpenWindows = () =>
  useList<OpenWindow>("open_windows", async () => (await import("./demo")).demoWindows);

/** Jogos escolhidos e programas abertos. */
export function usePanelGames() {
  const {
    list: games,
    failed,
    setList,
  } = useList<PanelGame>("panel_games", async () => (await import("./demo")).demoGames);
  /** Mostra a chave virar sem esperar a próxima leitura. */
  const turn = (path: string, on: boolean) =>
    setList((old) => old && old.map((game) => (game.path === path ? { ...game, on } : game)));
  return { games, failed, turn };
}
