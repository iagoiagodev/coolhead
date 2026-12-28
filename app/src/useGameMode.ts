import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import type { ComparisonInfo, Subject } from "./comparison";
import type { GameModeInfo, Named, Program } from "./gameMode";
import { DEMO } from "./useBench";

const EVERY_MS = 2000;

/** Lê, e continua lendo enquanto `live`. `demo` é o exemplo fora do app. */
function useLive<T>(command: string, live: boolean, demo: () => Promise<T>) {
  const [info, setInfo] = useState<T | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const load = useCallback(async () => {
    if (DEMO) setInfo(await demo());
    else await invoke<T>(command).then(setInfo, (error) => setProblem(String(error)));
    // O exemplo não muda.
  }, [command]);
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
  return { info, problem, send };
}

const query = (name: string) => new URLSearchParams(location.search).get(name) ?? "";

export function useGameMode(live: boolean) {
  const { info, problem, send } = useLive<GameModeInfo>("game_mode_info", live, async () =>
    (await import("./demo")).demoGameMode(query("modo")),
  );
  return {
    info,
    problem,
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
