import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type { BenchView, Outcome, PcSetup, TestPart } from "./bench";

export const DEMO = import.meta.env.DEV && !isTauri();

export interface BenchInfo {
  seconds: [TestPart, number][];
  results: Outcome[];
  view: BenchView;
}
export interface BenchPc {
  pc: PcSetup;
  disk: string | null;
}

export function useBench() {
  const [info, setInfo] = useState<BenchInfo | null>(null);
  const [pc, setPc] = useState<BenchPc | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(
    () => invoke<BenchInfo>("bench_info").then(setInfo, (error) => setProblem(String(error))),
    [],
  );

  useEffect(() => {
    if (DEMO) {
      const state = new URLSearchParams(location.search).get("testes") ?? "lista";
      void import("./demo").then(({ demoBench }) => {
        const { info, pc } = demoBench(state);
        setInfo(info);
        setPc(pc);
      });
      return;
    }
    const listener = listen<BenchView>("bench", ({ payload }) => {
      setInfo((old) => old && { ...old, view: payload });
      if (!payload.run) void load();
    });
    void listener.then(load);
    void invoke<BenchPc>("bench_pc").then(setPc, () => {});
    return () => void listener.then((stop) => stop());
  }, [load]);

  const send = async (command: string, args?: Record<string, unknown>) => {
    setProblem(null);
    if (DEMO) return;
    try {
      await invoke(command, args);
    } catch (error) {
      setProblem(String(error));
    }
  };
  return {
    info,
    pc,
    problem,
    start: (parts: readonly TestPart[]) => send("start_tests", { parts }),
    stop: () => send("stop_tests"),
    async setNote(result: Outcome, note: string) {
      await send("set_test_note", { id: result.id, part: result.part, note });
      if (!DEMO) await load();
    },
  };
}
export type Bench = ReturnType<typeof useBench>;
