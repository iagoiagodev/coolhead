import { useState, type ReactNode } from "react";
import { capital, when } from "./bench";
import {
  clock,
  fps,
  hour,
  playedTime,
  summary,
  type Played,
  type SessionsInfo,
} from "./played";
import { GameDialog } from "./GameDialog";
import { format } from "./logic";
import { gameLines, LIMITS, limitOf, type Exe, type GameLine, type Limit } from "./myGames";
import { hotkeyNames, type Hotkey } from "./panel";
import { Cunha, Icon, Pills, type IconName } from "./parts";
import { pairFor, recordings, type Pair } from "./recording";
import { ProgramsList } from "./ProgramsList";
import { ComparePage, RecordingPage } from "./RecordingPages";
import { Portrait } from "./Tests";
import { TurnOn } from "./TurnOn";
import { useMyGames } from "./useMyGames";
import type { SessionList } from "./useSessions";

interface Props {
  sessions: SessionList;
  fahrenheit: boolean;
  /** As teclas de gravar, quando existem. */
  hotkey: Hotkey | null;
}

const TABS = [
  ["jogos", "Meus jogos"],
  ["programas", "Programas abertos"],
] as const;

/** O jogo aberto e, dentro dele, uma gravação ou duas lado a lado. */
interface Place {
  key: string;
  recording?: number;
  pair?: Pair;
}

export function GamesPage(props: Props) {
  const { info } = props.sessions;
  const { fahrenheit } = props;
  const [place, setPlace] = useState<Place | null>(null);
  const [tab, setTab] = useState<(typeof TABS)[number][0]>("jogos");
  const [adjusting, setAdjusting] = useState<Exe | null>(null);
  const mine = useMyGames();
  if (!info) return <div className="page played" />;
  const rows = place ? info.rows.filter((played) => played.key === place.key) : [];
  const dialog = adjusting && (
    <GameDialog
      key={adjusting.path}
      game={adjusting}
      close={() => setAdjusting(null)}
      notGame={() => {
        void mine.setIsGame(adjusting, false);
        setAdjusting(null);
        setPlace(null);
      }}
    />
  );
  if (!place || !rows.length) {
    const lines = gameLines(info.rows, mine.games ?? []);
    return (
      <div className="page played">
        <header>
          <h1 className="hidden">Jogos</h1>
          <nav className="page-tabs" aria-label="Jogos">
            {TABS.map(([id, name]) => (
              <button
                key={id}
                type="button"
                aria-current={tab === id ? "page" : undefined}
                onClick={() => setTab(id)}
              >
                {name}
              </button>
            ))}
          </nav>
          <button
            type="button"
            className="button add-game"
            onClick={() => void mine.add().then((game) => game && setAdjusting(game))}
          >
            <Icon name="mais" size={18} />
            Adicionar jogo
          </button>
        </header>
        {mine.problem && <p role="alert">Não consegui mudar a lista de jogos: {mine.problem}</p>}
        {tab === "programas" ? (
          <ProgramsList adjust={setAdjusting} isGame={(game) => mine.setIsGame(game, true)} />
        ) : (
          <>
            <NowCard
              {...props}
              info={info}
              showPrograms={() => setTab("programas")}
              open={({ key, id, recorded }) => setPlace({ key, recording: recorded ? id : undefined })}
            />
            {lines.length ? (
              <List lines={lines} open={(key) => setPlace({ key })} adjust={setAdjusting} />
            ) : (
              <FirstSteps hotkey={props.hotkey} />
            )}
          </>
        )}
        {dialog}
      </div>
    );
  }
  const { key, recording, pair } = place;
  const path = mine.games?.find((game) => game.key === key)?.path ?? rows[0].game.path;
  const played = recordings(rows).find(({ id }) => id === recording);
  const compare = (chosen: Pair) => setPlace({ ...place, pair: chosen });
  return (
    <div className="page played">
      {pair ? (
        <ComparePage
          rows={rows}
          pair={pair}
          setPair={compare}
          fahrenheit={fahrenheit}
          back={() => setPlace({ key, recording })}
        />
      ) : played ? (
        <RecordingPage
          key={played.id}
          played={played}
          rows={rows}
          fahrenheit={fahrenheit}
          back={() => setPlace({ key })}
          compare={compare}
        />
      ) : (
        <History
          rows={rows}
          fahrenheit={fahrenheit}
          back={() => setPlace(null)}
          adjust={path ? () => setAdjusting({ path, name: rows[0].game.name }) : undefined}
          open={(id) => setPlace({ key, recording: id })}
          compare={compare}
        />
      )}
      {dialog}
    </div>
  );
}

function Card(props: {
  picture: ReactNode;
  icon: IconName;
  tone?: "ok" | "atencao" | "quiet";
  state: string;
  title: string;
  note?: ReactNode;
  record?: string;
  children?: ReactNode;
}) {
  const { picture, icon, tone = "quiet", state, title, note, record, children } = props;
  return (
    <section className="card now-card">
      <div className="picture">{picture}</div>
      <div className="now-text">
        <p className={`now-state ${tone}`} role="status">
          <Icon name={icon} />
          {state}
        </p>
        <h2 title={title}>{title}</h2>
        {note && <p className="now-note">{note}</p>}
        {record && (
          <p className="now-record">
            <Icon name="ok" size={18} />
            {record}
          </p>
        )}
      </div>
      {children}
    </section>
  );
}

const POSE = <Cunha size={104} mouth="open" style={{ rotate: "-18deg" }} />;

function PortraitNumber({ played, size }: { played: Played; size: number }) {
  if (!played.worst.length) return <Cunha size={size * 0.7} mouth="open" style={{ rotate: "-18deg" }} />;
  return (
    <>
      <Portrait worst={played.worst} size={size} />
      {played.average_fps != null && <b>{fps(played.average_fps)}</b>}
    </>
  );
}

function NowCard(
  props: Props & { info: SessionsInfo; open: (played: Played) => void; showPrograms: () => void },
) {
  const { sessions, info, fahrenheit, hotkey, open, showPrograms } = props;
  const { now, rows } = info;
  /** O tempo escolhido aqui vale só para este jogo aberto. */
  const [chosen, setChosen] = useState<{ path: string; limit: Limit } | null>(null);
  const problem = now.problem && `Não gravou: ${now.problem}.`;

  if (now.recording) {
    const { game, fps: value, elapsed_s, limit_s, marks } = now.recording;
    return (
      <Card
        picture={<Cunha size={104} />}
        icon="gravar"
        tone="ok"
        state="Gravando"
        title={game}
        note={
          marks
            ? `FPS, temperatura e uso das peças. ${marks} ${marks === 1 ? "momento marcado" : "momentos marcados"}.`
            : "FPS, temperatura e uso das peças"
        }
      >
        <p className="big">
          <b>{fps(value)}</b>
          FPS agora
        </p>
        <p className="big">
          <b>{clock(elapsed_s)}</b>
          {limit_s ? `de ${playedTime(limit_s)}` : "gravados"}
        </p>
        <button type="button" className="button main tall" onClick={sessions.stop}>
          Parar e salvar
        </button>
      </Card>
    );
  }
  const finished = rows.find((played) => played.id === now.finished);
  if (finished) {
    const { record_over: over } = finished;
    return (
      <Card
        key={finished.id}
        picture={<PortraitNumber played={finished} size={148} />}
        icon="historico"
        state={`${finished.recorded ? "Gravação" : "Última sessão"}, terminou às ${hour(finished.ended_ms)}`}
        title={`${finished.game.name}, ${playedTime(finished.duration_s)}`}
        note={summary(finished, fahrenheit)}
        record={over == null ? undefined : `Melhor 1% mais lento neste jogo. Antes era ${fps(over)}.`}
      >
        <div className="now-buttons">
          <button type="button" className="button tall" onClick={sessions.close}>
            Fechar
          </button>
          <button type="button" className="button main tall" onClick={() => open(finished)}>
            Ver sessão
          </button>
        </div>
      </Card>
    );
  }
  if (now.game) {
    const { name, path, seconds, limit_s } = now.game;
    const limit = chosen?.path === path ? chosen.limit : limitOf(limit_s);
    const last = rows.find((played) => played.recorded && played.key === path.toLowerCase());
    const recorded =
      last &&
      `Última gravação: ${when(last.ended_ms, new Date())}${last.average_fps == null ? "" : `, média de ${fps(last.average_fps)} FPS`}`;
    if (now.fps_state === "needs_permission") {
      return (
        <Card
          picture={POSE}
          icon="atencao"
          tone="atencao"
          state="Falta permissão"
          title={name}
          note="O Windows só libera a leitura do FPS com a sua permissão."
        >
          <TurnOn />
        </Card>
      );
    }
    return (
      <Card
        picture={<Cunha size={104} />}
        icon="ok"
        tone="ok"
        state="Aberto agora"
        title={name}
        note={problem ?? recorded ?? `Medindo há ${playedTime(seconds)}`}
      >
        <div className="record-now">
          <Pills
            label="Quanto gravar"
            options={LIMITS}
            value={limit}
            onChange={(limit) => setChosen({ path, limit })}
          />
          <div>
            {hotkey && (
              <p>
                No jogo, aperte{" "}
                {hotkeyNames(hotkey).map((key) => (
                  <kbd key={key}>{key}</kbd>
                ))}
              </p>
            )}
            <button
              type="button"
              className="button main tall"
              onClick={() => sessions.start(Number(limit) || null)}
            >
              Gravar
            </button>
          </div>
        </div>
      </Card>
    );
  }
  return (
    <Card
      picture={POSE}
      icon="jogos"
      state="Esperando"
      title="Nenhum jogo aberto"
      note={problem ?? "Abra um jogo e o Coolhead começa a medir sozinho."}
    >
      <button type="button" className="button tall" onClick={showPrograms}>
        Meu jogo não apareceu
      </button>
    </Card>
  );
}

function FirstSteps({ hotkey }: { hotkey: Hotkey | null }) {
  const keys = hotkey ? ` ou ${hotkeyNames(hotkey).join(" + ")}` : "";
  const steps: [IconName, string, string][] = [
    ["jogos", "Abra o jogo", "O nome dele aparece nesta tela."],
    ["gravar", "Grave um trecho", `Botão Gravar${keys}.`],
    ["testes", "Compare depois", "Mude os gráficos, grave de novo e veja a diferença em FPS."],
  ];
  return (
    <ol className="card first-steps">
      {steps.map(([icon, name, text]) => (
        <li key={name}>
          <Icon name={icon} size={28} />
          <h3>{name}</h3>
          <p>{text}</p>
        </li>
      ))}
    </ol>
  );
}

const record = (played: Played) =>
  played.record_over != null && (
    <small className="record-seal">Recorde, era {fps(played.record_over)}</small>
  );

function List(props: { lines: GameLine[]; open: (key: string) => void; adjust: (game: Exe) => void }) {
  const { lines, open, adjust } = props;
  const today = new Date();
  return (
    <div className="card games-list">
      <table>
        <thead>
          <tr>
            <th>Jogo</th>
            <th>Última vez</th>
            <th>FPS médio</th>
            <th>1% mais lento</th>
            <th>Sessões</th>
            <th>
              <span className="hidden">Abrir</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {lines.map(({ key, name, path, last, count }) => (
            <tr key={key}>
              <td title={name}>{name}</td>
              <td>{last ? capital(when(last.ended_ms, today)) : "Ainda não jogado"}</td>
              <td className="figure">{fps(last?.average_fps ?? null)}</td>
              <td className="figure">
                {fps(last?.low_1pct_fps ?? null)}
                {last && record(last)}
              </td>
              <td>{count}</td>
              <td>
                <button
                  type="button"
                  className="button"
                  aria-label={`${last ? "Ver" : "Ajustar"}: ${name}`}
                  onClick={() => (last ? open(key) : adjust({ path: path!, name }))}
                >
                  {last ? "Ver" : "Ajustar"}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function History(props: {
  rows: Played[];
  fahrenheit: boolean;
  back: () => void;
  /** Sem o arquivo do jogo, não há o que ajustar. */
  adjust?: () => void;
  open: (id: number) => void;
  compare: (pair: Pair) => void;
}) {
  const { rows, fahrenheit, back, adjust, open, compare } = props;
  const recorded = recordings(rows);
  const pair = recorded.length ? pairFor(rows, recorded[0].id) : null;
  const today = new Date();
  const heat = (played: Played, part: "cpu" | "gpu") =>
    format(played[part]?.celsius, "temp", fahrenheit);
  return (
    <>
      <header className="with-back">
        <button type="button" className="button round" aria-label="Voltar" title="Voltar" onClick={back}>
          <Icon name="voltar" />
        </button>
        <div>
          <h1>{rows[0].game.name}</h1>
          <p>{rows.length === 1 ? "1 sessão guardada" : `${rows.length} sessões guardadas`}</p>
        </div>
        {adjust && (
          <button type="button" className="button large" onClick={adjust}>
            Ajustar
          </button>
        )}
        {pair && (
          <button type="button" className="button main large" onClick={() => compare(pair)}>
            Comparar gravações
          </button>
        )}
      </header>
      <div className="card games-list">
        <table>
          <thead>
            <tr>
              <th>Quando</th>
              <th>Tempo</th>
              <th>FPS médio</th>
              <th>1% mais lento</th>
              <th>Placa, máx.</th>
              <th>Processador, máx.</th>
              {recorded.length > 0 && (
                <th>
                  <span className="hidden">Abrir</span>
                </th>
              )}
            </tr>
          </thead>
          <tbody>
            {rows.map((played) => (
              <tr key={`${played.id} ${played.recorded}`}>
                <td>
                  <div className="session">
                    <span>{played.worst.length > 0 && <Portrait worst={played.worst} size={56} />}</span>
                    <div>
                      {capital(when(played.ended_ms, today))}
                      {played.recorded && (
                        <small>{played.note ? `Gravação: ${played.note}` : "Gravação"}</small>
                      )}
                    </div>
                  </div>
                </td>
                <td>{playedTime(played.duration_s)}</td>
                <td className="figure">{fps(played.average_fps)}</td>
                <td className="figure">
                  {fps(played.low_1pct_fps)}
                  {record(played)}
                </td>
                <td>{heat(played, "gpu")}</td>
                <td>{heat(played, "cpu")}</td>
                {recorded.length > 0 && (
                  <td>
                    {played.recorded && (
                      <button
                        type="button"
                        className="button"
                        aria-label={`Ver a gravação de ${when(played.ended_ms, today)}`}
                        onClick={() => open(played.id)}
                      >
                        Ver
                      </button>
                    )}
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  );
}
