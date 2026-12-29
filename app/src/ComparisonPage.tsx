import { useState, type CSSProperties } from "react";
import {
  changesOf,
  compare,
  limitText,
  measuresOf,
  PER_SIDE,
  place,
  resultText,
  sideNames,
  signed,
  subjectTitle,
  testNumber,
  type Compared,
  type Measure,
  type Subject,
  type Test,
} from "./comparison";
import type { GameModeInfo, Named } from "./gameMode";
import { hotkeyNames, type Hotkey } from "./panel";
import { clock, fps } from "./played";
import { Icon } from "./parts";
import { TurnOn } from "./TurnOn";
import { Dialog, Notes, Problem } from "./TweaksParts";
import type { Comparison } from "./useGameMode";
import type { SessionList } from "./useSessions";

function Head({ test, back, action }: { test: Test; back: () => void; action: [string, () => void] }) {
  return (
    <header className="with-back">
      <button type="button" className="button round" aria-label="Voltar" title="Voltar" onClick={back}>
        <Icon name="voltar" />
      </button>
      <div>
        <h1>{subjectTitle(test.subject)}</h1>
        <p>{test.game.name}, mesmo trecho, 1 min por teste</p>
      </div>
      <button type="button" className="button" onClick={action[1]}>
        {action[0]}
      </button>
    </header>
  );
}

const Legend = ({ names }: { names: [string, string] }) => (
  <p className="legend">
    {names.map((name, index) => (
      <span key={name}>
        <svg width="14" height="14" aria-hidden="true">
          <circle cx="7" cy="7" r="5" className={index ? "with" : "without"} />
        </svg>
        {name}
      </span>
    ))}
    <span>{PER_SIDE} testes de cada lado</span>
  </p>
);

function Line({ name, unit, measure, compared, order }: {
  name: string;
  unit: string;
  measure: keyof Measure;
  compared: Compared | null;
  order: number;
}) {
  if (!compared) {
    return (
      <li>
        <b>{name}</b>
        <span className="none">Faltou leitura em algum teste</span>
        <span className="end">—</span>
      </li>
    );
  }
  const { without, with: after, before, gain } = compared;
  const at = place(compared, measure);
  const x = (value: number) => `${3 + at(value) * 94}%`;
  return (
    <li style={{ "--ordem": order } as CSSProperties}>
      <b>{name}</b>
      <svg height="60" aria-hidden="true">
        <line x1="4" x2="99%" y1="18" y2="18" />
        <line x1="4" x2="99%" y1="42" y2="42" />
        {without.map((value, index) => (
          <circle key={index} className="without" cx={x(value)} cy="18" r="6" />
        ))}
        {after.map((value, index) => (
          <circle
            key={index}
            className="with"
            cx={x(value)}
            cy="42"
            r="7"
            style={{ "--antes": x(before), "--vez": index } as CSSProperties}
          />
        ))}
      </svg>
      <span className="end">
        {gain == null ? "Sem diferença" : <b>{signed(gain) + unit}</b>}
        <small>
          {compared.before} e {compared.after}
          {unit}
        </small>
      </span>
    </li>
  );
}

export function Result(props: {
  test: Test;
  back: () => void;
  again: () => void;
  /** Voltar ao que era e ficar com o que foi testado. */
  choices: [[string, () => void], [string, () => void]];
}) {
  const { test, back, choices } = props;
  const [undo, keep] = choices;
  const average = compare(test, "average_fps");
  const changes = changesOf(test);
  const limit = limitText(test);
  return (
    <>
      <Head test={test} back={back} action={["Testar de novo", props.again]} />
      <section className="card versus">
        <div className="sum">
          <h2>FPS médio</h2>
          {average?.gain == null ? (
            <p className="same">Sem diferença</p>
          ) : (
            <p className="gain">
              <b>{signed(average.gain)}</b> FPS
            </p>
          )}
          <p>{resultText(test)}</p>
          {changes.length > 0 && (
            <div className="receipt">
              <h3>O que mudou</h3>
              <dl>
                {changes.map(([name, value]) => (
                  <div key={name}>
                    <dt>{name}</dt>
                    <dd>{value}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}
          {limit && <p className="limit">{limit}</p>}
        </div>
        <div className="lines">
          <Legend names={sideNames(test.subject)} />
          <ul>
            {measuresOf(test).map(([measure, name, unit], order) => (
              <Line
                key={measure}
                name={name}
                unit={unit}
                measure={measure}
                compared={compare(test, measure)}
                order={order}
              />
            ))}
          </ul>
        </div>
      </section>
      <footer className="decide">
        <p>
          Quando os testes dos dois lados se misturam, o Coolhead mostra “Sem diferença”. Mesmo separados, 1 em cada
          10 pode ser sorte: na dúvida, teste de novo. Vale só para este jogo e este PC.
        </p>
        <button type="button" className="button large" onClick={undo[1]}>
          {undo[0]}
        </button>
        <button type="button" className="button main large" onClick={keep[1]}>
          {keep[0]}
        </button>
      </footer>
    </>
  );
}

export function Running(props: {
  comparison: Comparison;
  test: Test;
  sessions: SessionList;
  hotkey: Hotkey | null;
  back: () => void;
  /** Aplicar ou desfazer os ajustes, para o lado que falta. */
  change: (on: boolean) => void;
  busy: boolean;
}) {
  const { comparison, test, sessions, hotkey, back } = props;
  const { next, now: side, note } = comparison.info!;
  const now = sessions.info?.now;
  const recording = now?.recording?.game === test.game.name ? now.recording : null;
  const open = now?.game?.name === test.game.name;
  const names = sideNames(test.subject);
  const mode = test.subject.kind === "game-mode";
  const several = test.subject.kind === "tweaks" && test.subject.tweaks.length > 1;
  const wanted = mode ? "o Modo Jogo" : several ? "os ajustes" : "o ajuste";
  const groups = test.with_first ? [true, false] : [false, true];
  const what = () => {
    if (recording) {
      return (
        <>
          <h2>Gravando</h2>
          <p className="gain">
            <b>{clock(recording.elapsed_s)}</b> de 1:00
          </p>
          <p>Continue jogando o mesmo trecho.</p>
        </>
      );
    }
    if (!mode && side == null && !props.busy) {
      return (
        <>
          <h2>Conferindo {wanted}</h2>
          <p>Leva alguns segundos.</p>
        </>
      );
    }
    if (!mode && side !== next) {
      return (
        <>
          <h2>{next ? `Agora aplique ${wanted}` : `Agora desfaça ${wanted}`}</h2>
          <p>Feche o jogo antes. Depois, abra de novo e volte ao mesmo trecho.</p>
          <button
            type="button"
            className="button main large"
            disabled={props.busy}
            onClick={() => props.change(!!next)}
          >
            {props.busy ? "Trabalhando..." : next ? "Aplicar" : "Desfazer"}
          </button>
        </>
      );
    }
    if (!open) {
      return (
        <>
          <h2>Abra {test.game.name}</h2>
          <p>Vá até um trecho que dê para repetir igual, com 1 minuto ou mais.</p>
        </>
      );
    }
    if (now?.fps_state === "needs_permission") {
      return (
        <>
          <h2>Falta permissão</h2>
          <TurnOn note="O Windows só libera a leitura do FPS com a sua permissão." />
        </>
      );
    }
    if (side !== next) {
      return (
        <>
          <h2>{next ? "Ligando" : "Desligando"} o Modo Jogo</h2>
          <p>Leva alguns segundos.</p>
        </>
      );
    }
    return (
      <>
        <h2>Volte ao começo do trecho</h2>
        {hotkey ? (
          <p>
            No jogo, aperte{" "}
            {hotkeyNames(hotkey).map((key) => (
              <kbd key={key}>{key}</kbd>
            ))}
            . A gravação para sozinha em 1 minuto.
          </p>
        ) : (
          <>
            <p>A gravação para sozinha em 1 minuto. Um atalho de gravar, em Ajustes, evita sair do jogo.</p>
            <button type="button" className="button main large" onClick={() => sessions.start(60)}>
              Gravar 1 minuto
            </button>
          </>
        )}
      </>
    );
  };
  return (
    <>
      <Head test={test} back={back} action={["Desistir", () => void comparison.cancel().then(back)]} />
      {comparison.problem && <Problem text={comparison.problem} />}
      {note && !recording && <Problem text={note} />}
      {now?.problem && !recording && <Problem text={`Não gravou: ${now.problem}.`} />}
      <section className="card versus running">
        <div className="sum" role="status">
          <small>
            Teste {testNumber(test)} de {PER_SIDE * 2}, {next ? "com" : "sem"} {wanted}
          </small>
          {what()}
        </div>
        <ol>
          {groups.map((on) => {
            const done = on ? test.with : test.without;
            return (
              <li key={String(on)} aria-current={on === next ? "step" : undefined}>
                <h3>{names[on ? 1 : 0]}</h3>
                <div>
                  {Array.from({ length: PER_SIDE }, (_, index) => (
                    <p key={index} className={done[index] ? "done" : undefined}>
                      <b>{done[index] ? fps(done[index].average_fps) : index + 1}</b>
                      <small>{done[index] ? "FPS" : "Falta"}</small>
                    </p>
                  ))}
                </div>
              </li>
            );
          })}
        </ol>
      </section>
      <footer className="decide">
        <p>
          Repita sempre o mesmo trecho, com os mesmos gráficos. Pode fechar esta tela: o teste continua aberto por 24
          horas.
        </p>
      </footer>
    </>
  );
}

/** Escolhe o jogo e avisa o que vai acontecer. */
export function StartTest(props: {
  subject: Subject;
  mode: GameModeInfo;
  hasOpen: boolean;
  close: () => void;
  start: (game: Named) => void;
}) {
  const { subject, mode, hasOpen, close } = props;
  const { games } = mode;
  const [path, setPath] = useState((games.find((game) => game.on) ?? games[0])?.path);
  const game = games.find((other) => other.path === path);
  const isMode = subject.kind === "game-mode";
  const closing = isMode ? mode.programs.filter((program) => program.close).map(({ name }) => name) : [];
  return (
    <Dialog
      title="Testar FPS no jogo?"
      close={close}
      cancel="Cancelar"
      action="Começar"
      disabled={!game}
      act={() => game && props.start(game)}
    >
      <p>
        O Coolhead mede o FPS em 6 gravações de 1 minuto, no mesmo trecho do jogo: 3 sem {isMode ? "o Modo Jogo" : "a mudança"} e 3 com.
      </p>
      {games.length ? (
        <label className="which">
          <b>Jogo</b>
          <select value={path} onChange={(event) => setPath(event.target.value)}>
            {games.map((game) => (
              <option key={game.path} value={game.path}>
                {game.name}
              </option>
            ))}
          </select>
        </label>
      ) : (
        <p>O Coolhead ainda não conhece nenhum jogo deste PC. Abra o jogo uma vez e volte aqui.</p>
      )}
      <Notes
        items={[
          isMode
            ? ["otimizar", "O Coolhead liga e desliga o Modo Jogo sozinho durante o teste."]
            : ["otimizar", "Nada muda agora. No meio do teste, o Coolhead pede para você aplicar ou desfazer."],
          ...(closing.length
            ? ([["app", `Nos 3 testes com ele, fecha: ${closing.join(", ")}.`]] as ["app", string][])
            : []),
          ...(hasOpen ? ([["atencao", "O teste que está pela metade será descartado."]] as ["atencao", string][]) : []),
        ]}
      />
    </Dialog>
  );
}
