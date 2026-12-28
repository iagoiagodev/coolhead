import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type { Now, SessionsInfo } from "./played";
import { DEMO } from "./useBench";

/** As partidas guardadas e o que acontece agora. */
export function useSessions() {
  const [info, setInfo] = useState<SessionsInfo | null>(null);
  const load = useCallback(() => invoke<SessionsInfo>("sessions_info").then(setInfo, () => {}), []);

  useEffect(() => {
    if (DEMO) {
      const state = new URLSearchParams(location.search).get("jogos") ?? "nenhum";
      void import("./demo").then(({ demoSessions }) => setInfo(demoSessions(state)));
      return;
    }
    const listener = listen<Now>("sessions", ({ payload }) =>
      setInfo((old) => old && { ...old, now: payload }),
    );
    return () => void listener.then((stop) => stop());
  }, []);
  // A lista só é lida de novo quando ganha uma partida.
  const revision = info?.now.revision;
  useEffect(() => {
    if (!DEMO) void load();
  }, [revision, load]);

  const send = (command: string, args?: Record<string, unknown>) => {
    if (!DEMO) void invoke(command, args);
  };
  return {
    info,
    start: (limit: number | null) => send("start_recording", { limitS: limit }),
    stop: () => send("stop_recording"),
    close: () => {
      setInfo((old) => old && { ...old, now: { ...old.now, finished: null } });
      send("close_summary");
    },
  };
}
export type SessionList = ReturnType<typeof useSessions>;
