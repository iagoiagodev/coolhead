import { invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Cunha } from "./parts";
import { TURNING_ON, useTurnOn, type ServiceState } from "./TurnOn";

const REFUSED_KEY = "coolhead-servico-recusado";

const POLL_MS = 500;

/** `null` até a primeira resposta. Acompanha o serviço enquanto ele liga. */
export function useServiceState() {
  const [state, setState] = useState<ServiceState | null>(isTauri() ? null : "current");
  useEffect(() => {
    if (!isTauri()) return;
    let timer: number | undefined;
    let closed = false;
    const ask = async () => {
      const now = await invoke<ServiceState>("service_state");
      if (closed) return;
      setState(now);
      if (now === "turning_on") timer = window.setTimeout(ask, POLL_MS);
    };
    void ask();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, []);
  return state;
}

/** Aberto como administrador, o serviço antigo se atualiza sozinho. Sem isso, pergunta uma vez por versão. */
export function useOldService(version: string) {
  const state = useServiceState();
  const [old, setOld] = useState(false);
  useEffect(() => {
    if (!version) return;
    if (!isTauri()) {
      setOld(new URLSearchParams(location.search).get("servico") === "antigo");
      return;
    }
    setOld(state === "old" && localStorage.getItem(REFUSED_KEY) !== version);
  }, [version, state]);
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
      <p>Com ela, o Coolhead mostra o FPS, a placa-mãe e a saúde dos discos mesmo sem administrador.</p>
      <p role="status">
        {step === "pedindo"
          ? TURNING_ON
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
          Atualizar leitura
        </button>
      </div>
    </section>
  );
}
