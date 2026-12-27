import { getVersion } from "@tauri-apps/api/app";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

const SEARCH_EVERY_MS = 6 * 3_600_000;

/** A versão nova só aparece depois de baixada. Se a pessoa ignorar, entra na próxima abertura. */
export function useUpdate() {
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    if (!isTauri()) {
      if (import.meta.env.DEV) {
        void import("../package.json").then(({ version }) => setCurrent(version));
        setNext(new URLSearchParams(location.search).get("versao"));
      }
      return;
    }
    void getVersion().then(setCurrent);
    const search = () =>
      void invoke<string | null>("download_update").then((found) => found && setNext(found));
    search();
    const timer = setInterval(search, SEARCH_EVERY_MS);
    return () => clearInterval(timer);
  }, []);

  /** Quando dá certo, o app fecha sozinho. */
  const install = async () => {
    setInstalling(true);
    setProblem("");
    try {
      await invoke("install_update");
    } catch (error) {
      setProblem(`Não atualizou: ${String(error)}`);
      setInstalling(false);
    }
  };
  return { current, next, installing, problem, install };
}

type State = ReturnType<typeof useUpdate>;

export function UpdateButton({ next, installing, install }: State) {
  if (!next) return null;
  const hint = `Reiniciar e atualizar para ${next}`;
  return (
    <button
      type="button"
      className="update"
      title={hint}
      aria-label={installing ? "Atualizando" : hint}
      disabled={installing}
      onClick={() => void install()}
    >
      <svg width="15" height="15" viewBox="0 0 15 15" aria-hidden="true">
        <path d="M12.7 7.5A5.2 5.2 0 1 1 10.9 3.56M11.3 1.3V4H8.6" />
      </svg>
      {installing ? "Atualizando" : "Atualizar"}
    </button>
  );
}
