import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import type { CleanGroup, Cleaned, Found, StartupInfo, WindowsPage } from "./maintenance";
import { DEMO } from "./useBench";

export async function openWindows(page: WindowsPage) {
  if (!DEMO) await invoke("open_windows_settings", { page });
}

export function useStartup() {
  const [info, setInfo] = useState<StartupInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (DEMO) {
      const { demoStartup } = await import("./demo");
      setInfo(demoStartup());
      return;
    }
    await invoke<StartupInfo>("startup_info").then(setInfo, (error) => setProblem(String(error)));
  }, []);
  // A pessoa pode ter mudado no Windows enquanto a janela estava atrás.
  useEffect(() => {
    void load();
    if (DEMO) return;
    const again = () => void load();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [load]);

  return {
    info,
    busy,
    problem,
    /** Um por vez: cada troca espera a outra. */
    async set(list: [id: string, on: boolean][]) {
      setProblem(null);
      if (DEMO) return;
      setBusy(true);
      try {
        for (const [id, on] of list) {
          if (await invoke<boolean>("set_startup", { id, on })) continue;
          setProblem("Você não deu a permissão de administrador. O programa ficou como estava.");
          break;
        }
      } catch (error) {
        setProblem(`O Windows não aceitou a mudança: ${error}`);
      } finally {
        await load();
        setBusy(false);
      }
    },
  };
}
export type Startup = ReturnType<typeof useStartup>;

export function useCleanup() {
  const [found, setFound] = useState<Found[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [cleaned, setCleaned] = useState<Cleaned | null>(null);

  const load = useCallback(async () => {
    if (DEMO) {
      const { demoCleanup } = await import("./demo");
      setFound(demoCleanup());
      return;
    }
    await invoke<Found[]>("cleanup_info").then(setFound, (error) => setProblem(String(error)));
  }, []);
  useEffect(() => void load(), [load]);

  return {
    found,
    busy,
    problem,
    cleaned,
    async clean(groups: CleanGroup[]) {
      setProblem(null);
      setCleaned(null);
      if (DEMO) return;
      setBusy(true);
      try {
        setCleaned(await invoke<Cleaned>("clean_files", { groups }));
      } catch (error) {
        setProblem(String(error));
      } finally {
        await load();
        setBusy(false);
      }
    },
  };
}
