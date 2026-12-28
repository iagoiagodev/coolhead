import { invoke, isTauri } from "@tauri-apps/api/core";
import { createContext, useContext, useEffect, useState } from "react";

export type ServiceState = "missing" | "old" | "current" | "turning_on";
/** Aberto sem administrador, o Windows pergunta. Com ele, liga direto. */
export const TURNING_ON = "Ligando. Se o Windows pedir sua permissão, aceite.";

/** O convite para atualizar já está na tela: o botão dele basta. */
export const Inviting = createContext(false);

/** Depois do sim da pessoa, quanto esperar a primeira leitura antes de mostrar o botão de novo. */
const FIRST_READING_MS = 10_000;

/** Se o serviço já estiver ligando desde a abertura, espera por ele em vez de oferecer o botão. */
export function useTurnOn() {
  const [step, setStep] = useState<"parado" | "pedindo" | "lendo">("parado");
  const [problem, setProblem] = useState("");
  const [old, setOld] = useState(!isTauri() && new URLSearchParams(location.search).get("servico") === "antigo");

  useEffect(() => {
    if (step !== "lendo") return;
    const timer = setTimeout(() => {
      setStep("parado");
      setProblem("O serviço ligou, mas a leitura não chegou.");
    }, FIRST_READING_MS);
    return () => clearTimeout(timer);
  }, [step]);

  useEffect(() => {
    if (!isTauri()) return;
    void invoke<ServiceState>("service_state").then((state) => {
      setOld(state === "old");
      if (state === "turning_on") void turnOn();
    });
  }, []);

  const turnOn = async () => {
    setStep("pedindo");
    setProblem("");
    try {
      const allowed = await invoke<boolean>("turn_on_service");
      setStep(allowed ? "lendo" : "parado");
      if (!allowed) setProblem("Você não deu a permissão. Nada mudou.");
    } catch (error) {
      setStep("parado");
      setProblem(`Não ligou: ${String(error)}.`);
    }
  };
  return { step, problem, old, turnOn };
}

/** Some sozinho quando a leitura chega. */
export function TurnOn({ note }: { note?: string }) {
  const { step, problem, old, turnOn } = useTurnOn();
  const inviting = useContext(Inviting);
  const text = {
    parado: problem || note,
    pedindo: TURNING_ON,
    lendo: "Esperando a primeira leitura.",
  }[step];
  return (
    <div className="turn-on">
      <p role="status">{text}</p>
      {step === "parado" && !inviting && (
        <button type="button" onClick={() => void turnOn()}>
          {old ? "Atualizar leitura" : "Ligar leitura"}
        </button>
      )}
    </div>
  );
}
