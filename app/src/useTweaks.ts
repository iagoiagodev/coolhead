import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { problemText, type Outcome, type TweakId, type TweaksInfo } from "./tweaks";
import { DEMO } from "./useBench";

export type Chosen = Partial<Record<TweakId, number | null>>;
/** O que a pessoa pediu e parou numa pergunta. */
type Question = { kind: "protection"; chosen: Chosen } | { kind: "changed"; list: TweakId[]; changed: TweakId[] };

export function useTweaks() {
  const [info, setInfo] = useState<TweaksInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [question, setQuestion] = useState<Question | null>(null);

  const load = useCallback(async () => {
    if (DEMO) {
      const state = new URLSearchParams(location.search).get("otimizar") ?? "lista";
      const { demoTweaks } = await import("./demo");
      setInfo(demoTweaks(state));
      if (state === "sem-ponto") setQuestion({ kind: "protection", chosen: { mouse: null } });
      if (state === "outro") setQuestion({ kind: "changed", list: ["mouse"], changed: ["mouse"] });
      return;
    }
    await invoke<TweaksInfo>("tweaks_info").then(setInfo, (error) => setProblem(String(error)));
  }, []);
  // Outro programa pode ter mudado algo enquanto a janela estava atrás.
  useEffect(() => {
    void load();
    if (DEMO) return;
    const again = () => void load();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [load]);

  /** Devolve se terminou sem problema. */
  const send = async (
    command: string,
    args: Record<string, unknown>,
    undoing: boolean,
    ask: (outcome: Outcome) => Question | null,
  ) => {
    setProblem(null);
    setQuestion(null);
    if (DEMO) return false;
    setBusy(true);
    try {
      const outcome = await invoke<Outcome>(command, args);
      const next = ask(outcome);
      const text = problemText(outcome, undoing);
      setQuestion(next);
      setProblem(text);
      return !next && !text;
    } catch (error) {
      setProblem(String(error));
      return false;
    } finally {
      await load();
      setBusy(false);
    }
  };

  return {
    info,
    busy,
    problem,
    question,
    closeQuestion: () => setQuestion(null),
    apply: (chosen: Chosen, turnOnProtection = false) =>
      send("apply_tweaks", { chosen: Object.entries(chosen), turnOnProtection }, false, ({ kind }) =>
        kind === "protection_off" ? { kind: "protection", chosen } : null,
      ),
    undo: (list: TweakId[], force = false) =>
      send("undo_tweaks", { list, force }, true, (outcome) =>
        outcome.kind === "changed" ? { kind: "changed", list, changed: outcome.tweaks } : null,
      ),
    async openRestore() {
      if (!DEMO) await invoke("open_restore").catch((error) => setProblem(String(error)));
    },
  };
}
export type Tweaks = ReturnType<typeof useTweaks>;
