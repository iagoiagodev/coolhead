import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

/** Depois do sim da pessoa, quanto esperar a primeira leitura antes de mostrar o botão de novo. */
const FIRST_READING_MS = 10_000;

/** Pede a permissão do Windows e liga, ou atualiza, o serviço que lê o PC. */
export function useTurnOn() {
  const [step, setStep] = useState<"parado" | "pedindo" | "lendo">("parado");
  const [problem, setProblem] = useState("");

  useEffect(() => {
    if (step !== "lendo") return;
    const timer = setTimeout(() => {
      setStep("parado");
      setProblem("O serviço ligou, mas a leitura não chegou.");
    }, FIRST_READING_MS);
    return () => clearTimeout(timer);
  }, [step]);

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
  return { step, problem, turnOn };
}

/** Some sozinho quando a leitura chega. */
export function TurnOn({ note }: { note?: string }) {
  const { step, problem, turnOn } = useTurnOn();
  const text = {
    parado: problem || note,
    pedindo: "Responda ao pedido do Windows.",
    lendo: "Esperando a primeira leitura.",
  }[step];
  return (
    <div className="turn-on">
      <p role="status">{text}</p>
      {step === "parado" && (
        <button type="button" onClick={() => void turnOn()}>
          Ligar leitura
        </button>
      )}
    </div>
  );
}
