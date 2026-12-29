import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ComparisonInfo, Subject } from "./comparison";
import type { GameModeInfo, InGame, Named, Program } from "./gameMode";
import { DEMO } from "./useBench";

const EVERY_MS = 2000;
const BACKGROUND_MS = 10_000;

/** Lê, e continua lendo enquanto `live`. `demo` é o exemplo fora do app. */
export function useLive<T>(
  command: string,
  live: boolean,
  demo: () => Promise<T>,
  args?: Record<string, unknown>,
) {
  const [info, setInfo] = useState<T | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // Uma resposta atrasada não troca a mais nova.
  const asked = useRef(0);
  const key = JSON.stringify(args);
  const load = useCallback(async () => {
    const turn = ++asked.current;
    if (DEMO) setInfo(await demo());
    else {
      await invoke<T>(command, args).then(
        (next) => turn === asked.current && setInfo(next),
        (error) => setProblem(String(error)),
      );
    }
    // O exemplo não muda, e `args` já está em `key`.
  }, [command, key]);
  useEffect(() => {
    void load();
    if (DEMO || !live) return;
    const timer = setInterval(() => void load(), EVERY_MS);
    return () => clearInterval(timer);
  }, [load, live]);
  /** Devolve a resposta, ou nada se falhou. */
  const send = async <R>(name: string, args: Record<string, unknown> = {}): Promise<R | undefined> => {
    setProblem(null);
    if (DEMO) return;
    try {
      return await invoke<R>(name, args);
    } catch (error) {
      setProblem(String(error));
      return;
    } finally {
      await load();
    }
  };
  return { info, problem, send, reload: load };
}

const query = (name: string) => new URLSearchParams(location.search).get(name) ?? "";

export function useGameMode(live: boolean) {
  const { info, problem, send } = useLive<GameModeInfo>("game_mode_info", live, async () =>
    (await import("./demo")).demoGameMode(query("modo")),
  );
  const [background, setBackground] = useState<InGame | null>(null);
  useEffect(() => {
    if (!live) return;
    const load = async () =>
      setBackground(
        DEMO
          ? (await import("./demo")).demoBackground(query("fundo"))
          : await invoke<InGame | null>("background_info").catch(() => null),
      );
    void load();
    const timer = setInterval(() => void load(), BACKGROUND_MS);
    return () => clearInterval(timer);
  }, [live]);
  return {
    info,
    problem,
    background,
    set: (part: "all" | "priority" | "power", on: boolean) => send("set_game_mode", { part, on }),
    setGame: ({ path, name }: Named, on: boolean) => send("set_game_mode_game", { game: { path, name }, on }),
    /** `null` tira da lista. */
    setProgram: ({ path, name }: Named, close: boolean | null) =>
      send("set_game_mode_program", { program: { path, name }, close }),
    undo: () => send("undo_game_mode"),
    programs: async (): Promise<Program[]> =>
      DEMO ? (await import("./demo")).demoPrograms() : invoke<Program[]>("game_mode_programs"),
  };
}
export type GameMode = ReturnType<typeof useGameMode>;

export function useComparison() {
  const { info, problem, send } = useLive<ComparisonInfo>("comparison_info", true, async () =>
    (await import("./demo")).demoComparison(query("comparar")),
  );
  return {
    info,
    problem,
    /** Devolve o número do teste. */
    start: (subject: Subject, { path, name }: Named) => send<number>("start_comparison", { subject, path, name }),
    cancel: () => send("cancel_comparison"),
  };
}
export type Comparison = ReturnType<typeof useComparison>;
