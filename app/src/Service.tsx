import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Cunha } from "./parts";
import { useTurnOn } from "./TurnOn";

const REFUSED_KEY = "coolhead-servico-recusado";

/** O app se atualiza sozinho, mas o serviço só com a permissão da pessoa. Pergunta uma vez por versão. */
export function useOldService(version: string) {
  const [old, setOld] = useState(false);
  useEffect(() => {
    if (!version) return;
    if (!isTauri()) {
      setOld(new URLSearchParams(location.search).get("servico") === "antigo");
      return;
    }
    if (localStorage.getItem(REFUSED_KEY) === version) return;
    void invoke<"missing" | "old" | "current">("service_state").then((state) => setOld(state === "old"));
  }, [version]);
  const close = (refused: boolean) => {
    if (refused) localStorage.setItem(REFUSED_KEY, version);
    setOld(false);
  };
  return { old, close };
}

export function ServiceCard({ close }: { close: (refused: boolean) => void }) {
  const { step, problem, turnOn } = useTurnOn();
  useEffect(() => {
    if (step === "lendo") close(false);
  }, [step]);
  return (
    <section className="news-card" aria-labelledby="servico">
      <h2 id="servico">
        <Cunha size={26} mouth="open" />
        Atualizar a leitura do PC
      </h2>
      <p>Com ela, o Coolhead mostra o FPS e a saúde dos discos sem abrir como administrador.</p>
      <p role="status">
        {step === "pedindo"
          ? "Responda ao pedido do Windows."
          : problem || "O Windows vai pedir sua permissão uma vez. Sem ela, tudo continua como está."}
      </p>
      <div className="now-buttons">
        <button type="button" className="button" disabled={step !== "parado"} onClick={() => close(true)}>
          Agora não
        </button>
        <button
          type="button"
          className="button main"
          disabled={step !== "parado"}
          onClick={() => void turnOn()}
        >
          Atualizar
        </button>
      </div>
    </section>
  );
}
