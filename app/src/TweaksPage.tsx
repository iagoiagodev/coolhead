import { useEffect, useRef, useState, type ReactNode } from "react";
import { capital } from "./bench";
import { Cunha, Icon, Pills, type IconName } from "./parts";
import {
  already,
  cardRange,
  count,
  endText,
  GROUPS,
  moment,
  target,
  TEXTS,
  valueText,
  type Group,
  type TweakId,
  type TweaksInfo,
  type TweakStatus,
} from "./tweaks";
import { useTweaks, type Chosen, type Tweaks } from "./useTweaks";

const LEVELS = [
  ["jogos", "Recomendado"],
  ["placa", "Avançado"],
] as const;

export function TweaksPage() {
  const tweaks = useTweaks();
  const { info, question } = tweaks;
  const [changes, setChanges] = useState(false);
  const [chosen, setChosen] = useState<Chosen>({});
  const [confirming, setConfirming] = useState(false);

  // O que foi ligado, ou mudou por fora, sai da escolha.
  const open = (id: TweakId) => {
    const status = info?.items.find((item) => item.tweak === id);
    return info && status && !status.on && !already(info, status);
  };
  const ready = Object.fromEntries(
    Object.entries(chosen).filter(([id]) => open(id as TweakId)),
  ) as Chosen;
  const apply = async (what: Chosen, turnOnProtection?: boolean) => {
    setConfirming(false);
    if (await tweaks.apply(what, turnOnProtection)) setChosen({});
  };

  return (
    <div className="page tweaks">
      {info && !changes && (
        <List
          tweaks={tweaks}
          info={info}
          chosen={ready}
          choose={setChosen}
          confirm={() => setConfirming(true)}
          openChanges={() => setChanges(true)}
        />
      )}
      {info && changes && <Changes tweaks={tweaks} info={info} back={() => setChanges(false)} />}
      {!info && (
        <>
          <header>
            <h1>Otimizações</h1>
          </header>
          {tweaks.problem ? <Problem text={tweaks.problem} /> : <p>Lendo os ajustes do Windows...</p>}
        </>
      )}
      {info && confirming && (
        <Confirm info={info} chosen={ready} close={() => setConfirming(false)} apply={() => void apply(ready)} />
      )}
      {question?.kind === "protection" && (
        <Dialog
          title="Nada foi mudado ainda"
          close={tweaks.closeQuestion}
          cancel="Cancelar"
          action="Ligar proteção e tentar de novo"
          act={() => void apply(question.chosen, true)}
        >
          <p>
            O Windows não criou o ponto de restauração porque a Proteção do Sistema está desligada no disco
            do Windows. Sem ele, o Coolhead não aplica ajustes.
          </p>
          <Notes
            items={[
              [
                "disco",
                "Ligar a proteção usa uma parte do disco para guardar os pontos. O Windows escolhe o tamanho.",
              ],
              ["app", "O Windows vai pedir sua permissão de administrador de novo."],
            ]}
          />
        </Dialog>
      )}
      {question?.kind === "changed" && (
        <Dialog
          title="Outro programa mudou isto depois"
          close={tweaks.closeQuestion}
          cancel="Deixar como está"
          action="Voltar mesmo assim"
          act={() => void tweaks.undo(question.list, true)}
        >
          <p>Desfazer apaga a mudança mais nova e volta ao valor de antes do Coolhead.</p>
          <ValueRows
            rows={question.changed.map((id) => [
              id,
              info?.items.find((item) => item.tweak === id)?.now,
              info?.entries.find((entry) => entry.tweak === id && entry.state === "on")?.before,
            ])}
          />
        </Dialog>
      )}
    </div>
  );
}

const Problem = ({ text }: { text: string }) => (
  <p className="notice atencao" role="alert">
    <Icon name="atencao" />
    {text}
  </p>
);

function List(props: {
  tweaks: Tweaks;
  info: TweaksInfo;
  chosen: Chosen;
  choose: (chosen: Chosen) => void;
  confirm: () => void;
  openChanges: () => void;
}) {
  const { tweaks, info, chosen, choose } = props;
  const [group, setGroup] = useState<Group>("jogos");
  // Ajuste que não existe neste PC não aparece.
  const groups = GROUPS.map((group) => ({
    ...group,
    items: group.tweaks.flatMap((id) => info.items.filter(({ tweak }) => tweak === id)),
  })).filter(({ items }) => items.length);
  const current = groups.find(({ id }) => id === group) ?? groups[0];
  const total = Object.keys(chosen).length;
  const toggle = (id: TweakId, value: number | null) => {
    const { [id]: old, ...others } = chosen;
    choose(old === undefined ? { ...chosen, [id]: value } : others);
  };

  return (
    <>
      <header>
        <div>
          <h1>Otimizações</h1>
          <p>Ajustes do Windows. Todos podem ser desfeitos.</p>
        </div>
        <div className="tools">
          {groups.length > 1 && (
            <Pills label="Nível" options={LEVELS} value={current.id} onChange={setGroup} />
          )}
          <button type="button" className="button" onClick={props.openChanges}>
            <Icon name="historico" />O que mudou
          </button>
        </div>
      </header>
      {info.recovered && (
        <p className="notice ok" role="status">
          <Icon name="ok" />
          Um ajuste ficou pela metade da última vez. O que dava para voltar sozinho já voltou.
        </p>
      )}
      {tweaks.problem && <Problem text={tweaks.problem} />}
      <div className="columns">
        <nav className="sections" aria-label="Grupos de ajustes">
          <h2>Ajustes do Windows</h2>
          {groups.map(({ id, name, icon }) => (
            <button
              key={id}
              type="button"
              aria-current={id === current.id ? "page" : undefined}
              onClick={() => setGroup(id)}
            >
              <Icon name={icon} />
              {name}
            </button>
          ))}
          <small>Defender, Windows Update e firewall não são alterados.</small>
        </nav>
        <div className="choices">
          <ul className="card">
            {current?.items.map((status) => (
              <Row
                key={status.tweak}
                info={info}
                status={status}
                chosen={chosen[status.tweak]}
                busy={tweaks.busy}
                toggle={(value) => toggle(status.tweak, value)}
                pick={(value) => choose({ ...chosen, [status.tweak]: value })}
                undo={() => void tweaks.undo([status.tweak])}
              />
            ))}
          </ul>
          <footer>
            <p role="status">
              {tweaks.busy
                ? "Trabalhando. Criar o ponto de restauração leva até um minuto."
                : total
                  ? `${total} ${total === 1 ? "escolhido" : "escolhidos"}`
                  : "Nada escolhido"}
            </p>
            <button
              type="button"
              className="button main large"
              disabled={!total || tweaks.busy}
              onClick={props.confirm}
            >
              {total ? `Aplicar ${count(total)}` : "Aplicar"}
            </button>
          </footer>
        </div>
      </div>
    </>
  );
}

function Row(props: {
  info: TweaksInfo;
  status: TweakStatus;
  /** `undefined`: não escolhido. */
  chosen: number | null | undefined;
  busy: boolean;
  toggle: (value: number | null) => void;
  pick: (value: number) => void;
  undo: () => void;
}) {
  const { info, status, chosen, busy } = props;
  const { tweak, now, on, changed } = status;
  const text = TEXTS[tweak];
  const range = cardRange(info, status);
  const same = already(info, status);
  const value = chosen ?? range?.suggested ?? null;
  const [label, note, warns] = changed
    ? ["Atenção", `Outro programa mudou: ${valueText(tweak, now)}`, true]
    : on
      ? ["Ligado pelo Coolhead", `Agora: ${valueText(tweak, now)}`, false]
      : same
        ? ["Já estava assim", `Agora: ${valueText(tweak, now)}`, false]
        : [text.warns ? "Atenção" : "O que esperar", text.expect, !!text.warns];
  return (
    <li>
      <label>
        {on || same ? (
          <Icon name="ok" size={26} />
        ) : (
          <input
            type="checkbox"
            checked={chosen !== undefined}
            disabled={busy}
            onChange={() => props.toggle(value)}
          />
        )}
        <span>
          <b>{text.name}</b>
          <small>{text.about}</small>
        </span>
      </label>
      <div className="expect">
        <small className={warns ? "warns" : undefined}>
          {warns && <Icon name="atencao" size={16} />}
          {label}
        </small>
        <span>{note}</span>
      </div>
      {on ? (
        <button type="button" className="undo" aria-label={`Desfazer: ${text.name}`} disabled={busy} onClick={props.undo}>
          Desfazer
        </button>
      ) : range && value != null && !same ? (
        <select
          aria-label={`Valor: ${text.name}`}
          value={value}
          disabled={busy}
          onChange={(event) => props.pick(Number(event.target.value))}
        >
          {options(tweak, range).map((option) => (
            <option key={option} value={option}>
              {valueText(tweak, { number: option })}
            </option>
          ))}
        </select>
      ) : (
        <i />
      )}
    </li>
  );
}

/** De cima para baixo. O clock anda de 105 em 105 MHz: de 15 em 15 a lista fica enorme. */
function options(tweak: TweakId, { min, max, step }: { min: number; max: number; step: number }) {
  const jump = tweak === "placa-clock" ? step * 7 : step;
  return Array.from({ length: Math.floor((max - min) / jump) + 1 }, (_, index) => max - index * jump);
}

type Values = [TweakId, TweaksInfo["items"][number]["now"] | undefined, TweaksInfo["items"][number]["now"] | undefined];
const ValueRows = ({ rows }: { rows: Values[] }) => (
  <dl>
    {rows.map(([id, from, to]) => (
      <div key={id}>
        <dt>{TEXTS[id].short}</dt>
        <dd>{from && valueText(id, from)}</dd>
        <dd>
          {to && valueText(id, to)}
          {from && to && valueText(id, from) === valueText(id, to) && ", como era antes"}
        </dd>
      </div>
    ))}
  </dl>
);

const Notes = ({ items }: { items: [IconName, string][] }) => (
  <ul>
    {items.map(([icon, text]) => (
      <li key={text}>
        <Icon name={icon} />
        {text}
      </li>
    ))}
  </ul>
);

function Confirm(props: { info: TweaksInfo; chosen: Chosen; close: () => void; apply: () => void }) {
  const { info, chosen } = props;
  const items = info.items.filter(({ tweak }) => chosen[tweak] !== undefined);
  return (
    <Dialog
      title={`Aplicar ${count(items.length)}?`}
      close={props.close}
      cancel="Cancelar"
      action="Criar ponto e aplicar"
      act={props.apply}
    >
      <ValueRows
        rows={items.map(({ tweak, now }) => [tweak, now, target(tweak, chosen[tweak] ?? undefined)])}
      />
      <Notes
        items={[
          ["escudo", "Primeiro, o Coolhead cria um ponto de restauração. Se falhar, nada muda."],
          ["app", "O Windows vai pedir sua permissão de administrador."],
          ["jogos", "Se um jogo estiver aberto, feche e abra de novo depois."],
        ]}
      />
    </Dialog>
  );
}

function Dialog(props: {
  title: string;
  children: ReactNode;
  cancel: string;
  action: string;
  close: () => void;
  act: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} className="heavy sure" aria-labelledby="pergunta" onClose={props.close}>
      <h2 id="pergunta">{props.title}</h2>
      {props.children}
      <footer>
        <button type="button" className="button large" onClick={props.close}>
          {props.cancel}
        </button>
        <button type="button" className="button main large" onClick={props.act}>
          {props.action}
        </button>
      </footer>
    </dialog>
  );
}

function Changes({ tweaks, info, back }: { tweaks: Tweaks; info: TweaksInfo; back: () => void }) {
  const today = new Date();
  const on = info.items.filter((item) => item.on).map((item) => item.tweak);
  return (
    <>
      <header>
        <div>
          <h1>O que mudou</h1>
          <p>
            {on.length
              ? `${count(on.length)} ${on.length === 1 ? "ligado" : "ligados"} agora. Desfazer volta ao valor que estava antes.`
              : "Nenhum ajuste ligado pelo Coolhead."}
          </p>
        </div>
        <div className="tools">
          <button type="button" className="button" onClick={back}>
            Voltar aos ajustes
          </button>
          {on.length > 0 && (
            <button
              type="button"
              className="button main"
              disabled={tweaks.busy}
              onClick={() => void tweaks.undo(on)}
            >
              Desfazer tudo
            </button>
          )}
        </div>
      </header>
      {tweaks.problem && <Problem text={tweaks.problem} />}
      {info.entries.length ? (
        <ul className="card changes">
          {info.entries.map((entry) => {
            const { tweak, before, after, at, state } = entry;
            const status = info.items.find((item) => item.tweak === tweak);
            const now = status?.now ?? (state === "on" ? after : before);
            return (
              <li key={`${tweak}${at}`}>
                <span>
                  <b>{TEXTS[tweak].name}</b>
                  <small>
                    Antes: {valueText(tweak, before)}. Agora: {valueText(tweak, now)}
                  </small>
                </span>
                <span>
                  {capital(moment(at, today))}
                  <small>Você</small>
                </span>
                {state === "on" ? (
                  <button
                    type="button"
                    className="button"
                    aria-label={`Desfazer: ${TEXTS[tweak].name}`}
                    disabled={tweaks.busy}
                    onClick={() => void tweaks.undo([tweak])}
                  >
                    <Icon name="desfazer" />
                    Desfazer
                  </button>
                ) : (
                  <small>{endText(entry, today)}</small>
                )}
              </li>
            );
          })}
        </ul>
      ) : (
        <div className="card nothing">
          <Cunha size={64} mouth="closed" />
          <h2>Nada mudado</h2>
          <p>Quando você aplicar um ajuste, ele aparece aqui com o valor de antes e o Desfazer.</p>
          <button type="button" className="button main" onClick={back}>
            Ver ajustes
          </button>
        </div>
      )}
      {info.restore_point != null && (
        <div className="card point">
          <Icon name="escudo" size={22} />
          <span>
            <b>Ponto de restauração</b>
            <small>Criado {moment(info.restore_point, today)}, antes dos ajustes</small>
          </span>
          <button type="button" className="button" onClick={() => void tweaks.openRestore()}>
            Abrir no Windows
          </button>
        </div>
      )}
    </>
  );
}
