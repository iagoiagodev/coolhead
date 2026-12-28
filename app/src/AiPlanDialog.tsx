// O plano que uma IA propôs. Nada muda até o clique em Aplicar, e só vai o que ficou marcado.
import { useEffect, useRef, useState } from "react";
import { clock, fromAi, type AiPlan } from "./ai";
import { Icon, type IconName } from "./parts";
import { LOCKED, PreviewDialog } from "./PreviewDialog";
import { already, count, problemText, target, TEXTS, valueText, type TweakId } from "./tweaks";
import { Notes, Problem } from "./TweaksParts";
import type { AiLink } from "./useAi";
import { useTweaks } from "./useTweaks";

export function AiPlanDialog(props: {
  ai: AiLink;
  plan: AiPlan;
  /** Segura o cartão na tela enquanto aplica e até a pessoa ler o resultado. */
  hold: (on: boolean) => void;
  applied: () => void;
}) {
  const { ai, plan, hold, applied } = props;
  const { info, problem: unread } = useTweaks();
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  // Um clique ou tecla que já estava a caminho de outro programa não pode responder.
  const [ready, setReady] = useState(false);
  const [removed, setRemoved] = useState<TweakId[]>([]);
  const [preview, setPreview] = useState(false);
  const [applying, setApplying] = useState(false);
  /** O que deu errado. O plano acabou, e só dá para fechar. */
  const [ended, setEnded] = useState<string | null>(null);
  useEffect(() => {
    dialog.current?.showModal();
    heading.current?.focus();
    const timer = setTimeout(() => setReady(true), 1000);
    return () => clearTimeout(timer);
  }, []);

  const rows = plan.items.map(({ tweak, reason }) => {
    const status = info?.items.find((item) => item.tweak === tweak);
    // Pode ter mudado por fora depois que o plano chegou.
    const open = info && status && !status.on && !already(info, status);
    return { tweak, reason, status, open, on: open && !removed.includes(tweak) };
  });
  const chosen = rows.filter(({ on }) => on);
  const locked = !ready || ai.busy || applying;
  const protection = plan.protection_off;

  const apply = async () => {
    setApplying(true);
    hold(true);
    const outcome = await ai.applyPlan(
      plan.id,
      chosen.map(({ tweak }) => tweak),
      protection,
    );
    setApplying(false);
    if (outcome?.kind === "protection_off") {
      // Já tentou ligar a proteção e não deu: o plano acabou.
      if (protection) setEnded("O Windows não ligou a Proteção do Sistema. Nada mudou.");
      else hold(false);
      return;
    }
    const text = outcome && problemText(outcome, false);
    if (outcome && !text) return applied();
    setEnded(text ?? "O plano não foi aplicado.");
  };
  const refuse = () => void ai.answer(plan.id, false);
  const texts = chosen.map(({ tweak }) => TEXTS[tweak]);
  const notes: [IconName, string][] = [
    ["escudo", "Primeiro, o Coolhead cria um ponto de restauração. Depois, cada ajuste tem Desfazer."],
    ["app", "Se o Windows pedir sua permissão de administrador, aceite."],
    ...(texts.some(({ restart }) => restart)
      ? ([["reiniciar", "A preferência de endereço só vale depois de reiniciar o PC."]] as [IconName, string][])
      : []),
    ...(texts.some(({ locks }) => locks) ? [LOCKED] : []),
  ];
  return (
    <dialog
      ref={dialog}
      className="heavy request plan"
      aria-labelledby="plano"
      onCancel={(event) => {
        // O Esc da prévia, que fica por cima, também passa por aqui.
        if (event.target !== event.currentTarget) return;
        event.preventDefault();
        if (ended) hold(false);
        else if (!locked) refuse();
      }}
    >
      <div>
        <p>
          Plano {fromAi(plan)}, {clock(plan.id)}
        </p>
        <h2 id="plano" ref={heading} tabIndex={-1}>
          {protection && !ended ? "Nada foi mudado ainda" : `Aplicar ${count(plan.items.length)}?`}
        </h2>
      </div>
      {protection && !ended && (
        <p>
          O Windows não criou o ponto de restauração porque a Proteção do Sistema está desligada no disco do
          Windows. Ligar usa uma parte do disco para guardar os pontos.
        </p>
      )}
      <ul className="plan-items" aria-label="Ajustes do plano" tabIndex={0}>
        {rows.map(({ tweak, reason, status, open, on }) => (
          <li key={tweak}>
            <label>
              <input
                type="checkbox"
                checked={Boolean(on)}
                disabled={!open || applying || ended != null}
                onChange={() =>
                  setRemoved((list) => (on ? [...list, tweak] : list.filter((other) => other !== tweak)))
                }
              />
              <b>{TEXTS[tweak].name}</b>
            </label>
            <div>
              {status && (
                <p className="plan-values">
                  {open ? (
                    <>
                      Agora: {valueText(tweak, status.now)}. Depois: <b>{valueText(tweak, target(tweak))}</b>
                    </>
                  ) : (
                    "Já está assim"
                  )}
                </p>
              )}
              <p>
                <small>Motivo da IA:</small> “{reason}”
              </p>
              <p>
                <small>Coolhead:</small> {TEXTS[tweak].expect}
              </p>
            </div>
          </li>
        ))}
      </ul>
      {!ended && !applying && <Notes items={notes} />}
      {applying && (
        <p role="status" className="notice">
          <Icon name="reiniciar" />
          Criando o ponto de restauração e aplicando. Pode levar alguns minutos.
        </p>
      )}
      {(ended || ai.problem || unread) && <Problem text={ai.problem ?? ended ?? unread!} />}
      <footer>
        {ended ? (
          <button type="button" className="button main large" onClick={() => hold(false)}>
            Fechar
          </button>
        ) : (
          <>
            <button
              type="button"
              className="button plain"
              disabled={!chosen.length || applying}
              onClick={() => setPreview(true)}
            >
              Ver antes e depois
            </button>
            <small>Sem resposta em 10 min, é recusado.</small>
            <button type="button" className="button large" disabled={locked} onClick={refuse}>
              Recusar
            </button>
            <button
              type="button"
              className="button main large"
              disabled={locked || !chosen.length}
              onClick={() => void apply()}
            >
              {protection ? "Ligar proteção e aplicar" : `Aplicar ${chosen.length}`}
            </button>
          </>
        )}
      </footer>
      {info && preview && (
        <PreviewDialog
          title="Antes e depois"
          info={info}
          items={chosen.flatMap(({ status }) => status ?? [])}
          chosen={{}}
          close={() => setPreview(false)}
          act={() => setPreview(false)}
        />
      )}
    </dialog>
  );
}
