import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type { AiInfo, AiKind } from "./ai";
import type { Outcome, TweakId } from "./tweaks";
import { DEMO } from "./useBench";

export function useAi() {
  const [info, setInfo] = useState<AiInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(
    () => invoke<AiInfo>("ai_info").then(setInfo, (error) => setProblem(String(error))),
    [],
  );

  useEffect(() => {
    if (DEMO) {
      const state = new URLSearchParams(location.search).get("ia") ?? "desligado";
      void import("./demo").then(({ demoAi }) => setInfo(demoAi(state)));
      return;
    }
    const listener = listen("ai", () => void load());
    void listener.then(load);
    return () => void listener.then((stop) => stop());
  }, [load]);

  /** `null` quando falhou. O motivo fica em `problem`. */
  const run = async <T,>(command: string, args?: Record<string, unknown>): Promise<{ value: T } | null> => {
    setProblem(null);
    setBusy(true);
    try {
      return { value: await invoke<T>(command, args) };
    } catch (error) {
      setProblem(String(error));
      return null;
    } finally {
      await load();
      setBusy(false);
    }
  };
  /** Verdadeiro quando deu certo. */
  const send = async (command: string, args?: Record<string, unknown>) =>
    DEMO || (await run(command, args)) != null;
  return {
    info,
    busy,
    problem,
    search: () => send("ai_info"),
    turn: (on: boolean) => {
      if (DEMO) setInfo((now) => now && { ...now, on });
      return send("set_ai_on", { on });
    },
    connect: (kind: AiKind) => send("connect_ai", { kind }),
    disconnect: (kind: AiKind) => send("disconnect_ai", { kind }),
    answer: (id: number, allow: boolean) => send("answer_ai_request", { id, allow }),
    applyPlan: async (id: number, chosen: TweakId[], turnOnProtection: boolean): Promise<Outcome | null> => {
      if (DEMO) return { kind: "refused" };
      const done = await run<Outcome>("apply_ai_plan", { id, chosen, turnOnProtection });
      return done && done.value;
    },
  };
}
export type AiLink = ReturnType<typeof useAi>;
