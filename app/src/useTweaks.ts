import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { problemText, TEXTS, type Outcome, type TweakId, type TweaksInfo } from "./tweaks";
import { DEMO } from "./useBench";

export type Chosen = Partial<Record<TweakId, number | null>>;
/** O que a pessoa pediu e parou numa pergunta. */
type Question = { kind: "protection"; chosen: Chosen } | { kind: "changed"; list: TweakId[]; changed: TweakId[] };

export function useTweaks() {
  const [info, setInfo] = useState<TweaksInfo | null>(null);
  const [busy, setBusy] = useState(false);
  /** Ligando e testando a placa: demora, e dá para parar. */
  const [testing, setTesting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [question, setQuestion] = useState<Question | null>(null);

  const load = useCallback(async () => {
    if (DEMO) {
      const state = new URLSearchParams(location.search).get("otimizar") ?? "lista";
      const { demoTweaks } = await import("./demo");
      setInfo(demoTweaks(state));
      setTesting(state === "testando");
      setBusy(state === "testando");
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
  // Um ajuste vigiado pode acabar a qualquer hora: a placa esquentou, o PC dormiu...
  const watching = !busy && !!info?.items.some(({ tweak, on }) => on && TEXTS[tweak].watched);
  useEffect(() => {
    if (!watching || DEMO) return;
    const timer = setInterval(() => void load(), 5000);
    return () => clearInterval(timer);
  }, [watching, load]);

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
    testing,
    problem,
    question,
    closeQuestion: () => setQuestion(null),
    async apply(chosen: Chosen, turnOnProtection = false) {
      setTesting(Object.keys(chosen).some((id) => TEXTS[id as TweakId].watched));
      const args = { chosen: Object.entries(chosen), turnOnProtection };
      const fine = await send("apply_tweaks", args, false, ({ kind }) =>
        kind === "protection_off" ? { kind: "protection", chosen } : null,
      );
      setTesting(false);
      return fine;
    },
    async stopTest() {
      if (!DEMO) await invoke("stop_card_test").catch((error) => setProblem(String(error)));
    },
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
