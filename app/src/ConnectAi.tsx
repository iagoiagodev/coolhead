import { useEffect, useRef, useState, type Ref } from "react";
import {
  appText,
  clock,
  fromAi,
  guide,
  otherConfig,
  partList,
  turnedText,
  type AiApp,
  type AiKind,
  type AiTest,
} from "./ai";
import { duration } from "./bench";
import { Icon, Switch, type IconName } from "./parts";
import { HeavyNotes } from "./Tests";
import type { AiLink } from "./useAi";

const QUESTION = "qual a temperatura do meu PC?";

export function ConnectAi({ ai }: { ai: AiLink }) {
  const [open, setOpen] = useState<AiKind | null>(null);
  const { info, busy } = ai;
  const problem = ai.problem ?? info?.problem;
  const shown = info?.on ? info.apps.find((app) => app.kind === open) : undefined;
  const button = useRef<HTMLButtonElement>(null);
  const toggle = useRef<HTMLInputElement>(null);
  /** O último ligar ou desligar feito aqui, já respondido. */
  const [turned, setTurned] = useState<{ on: boolean; done: boolean; from: Element | null } | null>(null);
  const turn = async (on: boolean) => {
    const from = document.activeElement;
    setOpen(null);
    setTurned(null);
    setTurned({ on, done: await ai.turn(on), from });
  };
  // O controle usado sai da tela, ou perde o foco enquanto espera. Um leitor de tela pode clicar sem mudar o foco.
  // Se a pessoa foi para outro lugar enquanto esperava, o foco fica lá.
  useEffect(() => {
    if (turned && [document.body, turned.from].includes(document.activeElement))
      (button.current ?? toggle.current)?.focus();
  }, [turned]);
  return (
    <>
      <p className="hidden" role="status">
        {turned?.done && turned.on === info?.on && turnedText(turned.on)}
      </p>
      <header>
        <div>
          <h1>Conectar IA</h1>
          <p className="quiet">Pergunte à sua IA por que o PC esquentou, ou peça um plano de ajustes.</p>
        </div>
        {info?.on && (
          <label className="actions turn">
            <span className="hidden">Conexão com a IA:</span>
            Ligado
            <Switch ref={toggle} checked disabled={busy} onChange={(on) => void turn(on)} />
          </label>
        )}
      </header>
      {problem && !shown && (
        <p className="notice atencao" role="alert">
          <Icon name="atencao" />
          {problem}
        </p>
      )}
      {info && !info.on && <Off button={button} busy={busy} turnOn={() => void turn(true)} />}
      {info?.on && !shown && <List ai={ai} apps={info.apps} open={setOpen} />}
      {shown && (
        <Steps
          key={shown.kind}
          ai={ai}
          app={shown}
          command={info!.command}
          back={() => setOpen(null)}
        />
      )}
      {info?.on && (
        <small>
          O que a IA ler é enviado para a empresa dela. A conexão só aceita programas deste PC.
        </small>
      )}
    </>
  );
}

function Off(props: { button: Ref<HTMLButtonElement>; busy: boolean; turnOn: () => void }) {
  const cards: [string, IconName, string[]][] = [
    ["Pode ler", "ok", ["Temperaturas e uso das peças", "Programas abertos", "Resultados dos testes", "Lista de ajustes e como estão"]],
    ["Só com o seu sim, a cada vez", "escudo", ["Começar um teste", "Aplicar os ajustes que ela propõe"]],
  ];
  return (
    <>
      <div className="ai-can">
        {cards.map(([title, icon, items]) => (
          <section key={title} className="ai-card">
            <h2>
              <Icon name={icon} size={22} />
              {title}
            </h2>
            {items.map((item) => (
              <p key={item}>{item}</p>
            ))}
          </section>
        ))}
      </div>
      <section className="ai-card before">
        <div>
          <h2>Antes de ligar</h2>
          <p>
            O que a IA ler aqui é enviado para a empresa dela, como em qualquer conversa. A conexão só
            aceita programas deste PC e você desliga quando quiser.
          </p>
        </div>
        <button
          ref={props.button}
          type="button"
          className="button main large"
          disabled={props.busy}
          onClick={props.turnOn}
        >
          Ligar conexão
        </button>
      </section>
    </>
  );
}

function List(props: { ai: AiLink; apps: AiApp[]; open: (kind: AiKind) => void }) {
  const { ai, apps, open } = props;
  const today = new Date();
  const row = (app: AiApp): [IconName, string, string, () => void] => {
    if (app.state === "connected")
      return ["ok", "Desconectar", "button plain", () => void ai.disconnect(app.kind)];
    const connect = () => void ai.connect(app.kind).then(() => open(app.kind));
    if (app.kind === "other") return ["mais", "Ver como", "button", connect];
    if (app.state === "waiting")
      return ["atencao", "Ver passos", "button", () => open(app.kind)];
    return ["app", "Conectar", "button main", connect];
  };
  return (
    <>
      <section className="ai-list">
        <header>
          <h2>IAs neste PC</h2>
          <button type="button" className="link" disabled={ai.busy} onClick={() => void ai.search()}>
            Procurar de novo
          </button>
        </header>
        <ul>
          {apps.map((app) => {
            const [icon, action, look, act] = row(app);
            return (
              <li key={app.kind} data-row={icon}>
                <Icon name={icon} size={24} />
                <div>
                  <b>{app.name}</b>
                  <small>{appText(app, today)}</small>
                </div>
                <button
                  type="button"
                  className={look}
                  aria-label={`${action}: ${app.name}`}
                  disabled={ai.busy}
                  onClick={act}
                >
                  {action}
                </button>
              </li>
            );
          })}
        </ul>
      </section>
      <dl className="ai-card ai-rules">
        <div>
          <Icon name="ok" size={24} />
          <dt>Pode ler</dt>
          <dd>temperaturas, programas abertos, testes e ajustes</dd>
        </div>
        <div>
          <Icon name="escudo" size={24} />
          <dt>Só com o seu sim</dt>
          <dd>começar teste e aplicar ajustes</dd>
        </div>
      </dl>
    </>
  );
}

function Step(props: { mark: number | IconName; title: string; note?: string }) {
  const { mark, title, note } = props;
  return (
    <div className="ai-step" data-row={mark}>
      <span>{typeof mark === "number" ? mark : <Icon name={mark} size={22} />}</span>
      <div>
        <b>{title}</b>
        {note && <small>{note}</small>}
      </div>
    </div>
  );
}

function CopyButton({ value, main }: { value: string; main?: boolean }) {
  const [state, setState] = useState<"Copiar" | "Copiado" | "Não copiou">("Copiar");
  useEffect(() => {
    if (state === "Copiar") return;
    const timer = setTimeout(() => setState("Copiar"), 2000);
    return () => clearTimeout(timer);
  }, [state]);
  return (
    <button
      type="button"
      className={main ? "button main" : "button"}
      onClick={() =>
        navigator.clipboard.writeText(value).then(
          () => setState("Copiado"),
          () => setState("Não copiou"),
        )
      }
    >
      <Icon name={state === "Copiado" ? "ok" : "copiar"} size={18} />
      <span aria-live="polite">{state}</span>
    </button>
  );
}

const Copy = ({ label, value }: { label: string; value: string }) => (
  <div className="ai-copy">
    <span>{label}</span>
    <code title={value}>{value}</code>
    <CopyButton value={value} />
  </div>
);

function Steps(props: { ai: AiLink; app: AiApp; command: string; back: () => void }) {
  const { ai, app, command, back } = props;
  const own = guide(app, command);
  const openbot = app.kind === "openbot";
  const connected = app.state === "connected";
  const who = own?.who ?? (openbot ? "o OpenBot" : "a outra IA");
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  return (
    <section className="ai-card ai-steps">
      <header>
        <button type="button" className="button round" aria-label="Voltar" onClick={back}>
          <Icon name="voltar" size={18} />
        </button>
        <h2 ref={heading} tabIndex={-1}>
          {own?.title ?? (openbot ? "Conectar o OpenBot" : "Outra IA")}
        </h2>
        {own && app.configured && (
          <button
            type="button"
            className="button plain"
            disabled={ai.busy}
            onClick={() => void ai.disconnect(app.kind).then((done) => done && back())}
          >
            Desconectar
          </button>
        )}
      </header>
      {own && (
        <>
          {app.configured ? (
            <Step mark="ok" title={own.added[0]} note={own.added[1]} />
          ) : (
            <div className="ai-failed" role="alert">
              <Step
                mark="atencao"
                title="O Coolhead não conseguiu adicionar a conexão"
                note={ai.problem ?? "Tente de novo ou adicione à mão, como está abaixo"}
              />
              <button
                type="button"
                className="button"
                disabled={ai.busy}
                onClick={() => void ai.connect(app.kind)}
              >
                Tentar de novo
              </button>
            </div>
          )}
          {app.configured && ai.problem && (
            <p className="notice atencao" role="alert">
              <Icon name="atencao" />
              {ai.problem}
            </p>
          )}
          <Step mark={connected ? "ok" : 2} title={own.reopen[0]} note={own.reopen[1]} />
          <Step
            mark={connected ? "ok" : 3}
            title={`Pergunte: ${QUESTION}`}
            note="A primeira resposta confirma a conexão"
          />
        </>
      )}
      {openbot && (
        <>
          <Step
            mark={1}
            title="No OpenBot, abra Marketplace, Apps, Connect to a custom MCP"
            note="Deixe em STDIO"
          />
          <Step mark={2} title="Preencha só estes dois campos" />
          <Copy label="Name" value="Coolhead" />
          <Copy label="Command to launch" value={command} />
          <Step
            mark={3}
            title="Salve e escolha os agentes que vão usar o Coolhead"
            note={`Depois pergunte a um deles: ${QUESTION}`}
          />
        </>
      )}
      {app.kind === "other" && (
        <>
          <p>
            Copie e cole na configuração de MCP dela. Funciona em programas instalados neste PC que
            aceitam MCP.
          </p>
          <div className="ai-json">
            <pre>{otherConfig(command)}</pre>
            <CopyButton main value={otherConfig(command)} />
          </div>
          <p className="notice atencao">
            <Icon name="atencao" size={22} />
            IA aberta no navegador não conecta. Use o aplicativo dela.
          </p>
        </>
      )}
      <div className="ai-wait" role="status">
        <Icon name={connected ? "ok" : "reiniciar"} size={22} />
        <b>{connected ? appText(app, new Date()) : `Esperando ${who}`}</b>
        {!connected && <small>Muda para “Conectado” sozinho</small>}
      </div>
      {own && !connected && (
        <div className="ai-manual">
          <small>{own.manual}</small>
          <Copy label={own.label} value={own.value} />
        </div>
      )}
    </section>
  );
}

/** Aparece em qualquer tela. O texto da IA vem sempre entre aspas. */
export function AiRequestDialog(props: {
  ai: AiLink;
  request: AiTest;
  blind: boolean;
  allowed: () => void;
}) {
  const { ai, request, blind, allowed } = props;
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  // Um clique ou tecla que já estava a caminho de outro programa não pode responder.
  const [ready, setReady] = useState(false);
  useEffect(() => {
    dialog.current?.showModal();
    heading.current?.focus();
    const timer = setTimeout(() => setReady(true), 1000);
    return () => clearTimeout(timer);
  }, []);
  const refuse = () => void ai.answer(request.id, false);
  const rows: [string, string][] = [
    ["O que testa", partList(request.parts)],
    ["Quanto demora", `Cerca de ${duration(request.seconds)}`],
    ["Na prática", "As ventoinhas aceleram e o PC fica lento até terminar"],
    ["Motivo da IA", request.reason ? `“${request.reason}”` : "A IA não disse o motivo"],
  ];
  return (
    <dialog
      ref={dialog}
      className="heavy request"
      aria-labelledby="pedido"
      onCancel={(event) => {
        event.preventDefault();
        if (ready && !ai.busy) refuse();
      }}
    >
      <div>
        <p>
          Pedido {fromAi(request)}, {clock(request.id)}
        </p>
        <h2 id="pedido" ref={heading} tabIndex={-1}>
          Começar um teste de desempenho?
        </h2>
      </div>
      <dl>
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <HeavyNotes blind={blind} />
      {ai.problem && (
        <p className="notice atencao" role="alert">
          <Icon name="atencao" />
          {ai.problem}
        </p>
      )}
      <footer>
        <small>Sem resposta em 2 min, é recusado.</small>
        <button
          type="button"
          className="button large"
          disabled={!ready || ai.busy}
          onClick={refuse}
        >
          Recusar
        </button>
        <button
          type="button"
          className="button main large"
          disabled={!ready || ai.busy}
          onClick={() => void ai.answer(request.id, true).then((done) => done && allowed())}
        >
          Permitir desta vez
        </button>
      </footer>
    </dialog>
  );
}
