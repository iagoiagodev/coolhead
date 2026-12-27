import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

const SEARCH_EVERY_MS = 6 * 3_600_000;

/** Aparece só quando a versão nova já foi baixada. Se a pessoa ignorar, entra na próxima abertura. */
export function Update() {
  const [version, setVersion] = useState<string | null>(null);
  const [problem, setProblem] = useState("");

  useEffect(() => {
    if (!isTauri()) {
      if (import.meta.env.DEV) setVersion(new URLSearchParams(location.search).get("versao"));
      return;
    }
    const search = () =>
      void invoke<string | null>("download_update").then((found) => found && setVersion(found));
    search();
    const timer = setInterval(search, SEARCH_EVERY_MS);
    return () => clearInterval(timer);
  }, []);

  if (!version) return null;
  const install = () =>
    invoke("install_update").catch((error) => setProblem(`Não atualizou: ${String(error)}.`));
  return (
    <div className="update" role="status">
      <span>{problem || `A versão ${version} está pronta.`}</span>
      <button type="button" onClick={() => void install()}>
        Reiniciar e atualizar
      </button>
    </div>
  );
}
