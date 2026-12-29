import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { capital, when } from "./bench";
import { fps, clock, playedTime, type Played } from "./played";
import { Icon, Pills } from "./parts";
import {
  aroundScale,
  choose,
  curvePath,
  figures,
  frameScale,
  fromZero,
  headlineOf,
  HEIGHT,
  heightOf,
  inDegrees,
  overTheTop,
  pairFor,
  recordings,
  rowsOf,
  ticks,
  warnings,
  WIDTH,
  type BeforeAfter,
  type Curve,
  type Opened,
  type Pair,
  type Scale,
} from "./recording";
import { fileDay, saveFile } from "./saveFile";
import { Portrait } from "./Tests";
import { Problem } from "./TweaksParts";
import { DEMO } from "./useBench";

interface Loaded<T> {
  /** De qual pedido é a resposta. */
  key: string;
  data?: T;
  problem?: string;
}
/** Lê do aplicativo, ou do exemplo fora dele. */
function useLoaded<T>(key: string, load: () => Promise<T>): Loaded<T> {
  const [loaded, setLoaded] = useState<Loaded<T>>({ key });
  useEffect(() => {
    let current = true;
    const save = (rest: Partial<Loaded<T>>) => current && setLoaded({ key, ...rest });
    load().then(
      (data) => save({ data }),
      (problem) => save({ problem: String(problem) }),
    );
    return () => {
      current = false;
    };
    // `load` muda a cada desenho; quem diz o que ler é a chave.
  }, [key]);
  return loaded.key === key ? loaded : { key };
}

function Back({ back }: { back: () => void }) {
  return (
    <button type="button" className="button round" aria-label="Voltar" title="Voltar" onClick={back}>
      <Icon name="voltar" />
    </button>
  );
}

function LineKind({ dotted }: { dotted: boolean }) {
  return (
    <svg className={dotted ? "line-kind dotted" : "line-kind"} width="28" height="6" aria-hidden="true">
      <path d="M2 3H26" />
    </svg>
  );
}

interface Line {
  name: string;
  curve: Curve;
  duration: number;
  dotted?: boolean;
}
function Chart(props: {
  label: string;
  lines: Line[];
  range: Scale | null;
  unit: string;
  marks?: number[];
}) {
  const { label, lines, range, unit, marks = [] } = props;
  if (!range) return <p className="no-curve">Sem leitura nesta gravação.</p>;
  const duration = Math.max(...lines.map((line) => line.duration), 0.001);
  const left = (at: number) => `${Math.min(100, (at / duration) * 100)}%`;
  return (
    <div className="recording-chart">
      <div className="curves">
        <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} preserveAspectRatio="none" role="img" aria-label={label}>
          <path
            className="grid"
            d={range.lines.map((value) => `M0 ${heightOf(value, range)}H${WIDTH}`).join("")}
          />
          {lines.map(({ name, curve, dotted }) => (
            <path
              key={name}
              className={dotted ? "curve dotted" : "curve"}
              d={curvePath(curve, duration, range)}
            />
          ))}
        </svg>
        {marks.map((at, index) => {
          // Com outra marca logo depois, o texto não cabe e fica só a linha.
          const room = ((marks[index + 1] ?? Infinity) - at) / duration > 0.18;
          return (
            <span
              key={at}
              className={at / duration > 0.8 ? "mark-line flipped" : "mark-line"}
              style={{ left: left(at) }}
              title={`Marcado em ${clock(at)}`}
            >
              {room && (
                <b>
                  <Icon name="marcar" size={18} />
                  Marcado em {clock(at)}
                </b>
              )}
            </span>
          );
        })}
      </div>
      <div className="levels" aria-hidden="true">
        {range.lines.map((value) => (
          <span key={value} style={{ top: `${heightOf(value, range)}%` }}>
            {value.toLocaleString("pt-BR")}
            {unit}
          </span>
        ))}
      </div>
      <div className="times" aria-hidden="true">
        {ticks(duration).map((at) => (
          <span key={at} style={{ left: left(at) }}>
            {clock(at)}
          </span>
        ))}
      </div>
    </div>
  );
}

const VIEWS = [
  ["frame", "Tempo por quadro"],
  ["fps", "FPS"],
  ["heat", "Temperatura"],
  ["use", "Uso"],
] as const;
type View = (typeof VIEWS)[number][0];

function RecordingChart(props: { opened: Opened; view: View; fahrenheit: boolean }) {
  const { opened, view, fahrenheit } = props;
  const { duration_s: duration, marks_s: marks } = opened;
  if (view === "frame") {
    const range = frameScale(opened);
    const over = overTheTop(opened, range);
    return (
      <>
        <Chart
          label="Tempo de cada quadro durante a gravação"
          lines={[{ name: "Quadro", curve: opened.frame_ms, duration }]}
          range={range}
          unit=" ms"
          marks={marks}
        />
        {over && <p className="chart-note">{over}</p>}
      </>
    );
  }
  if (view === "fps") {
    return (
      <Chart
        label="FPS durante a gravação"
        lines={[{ name: "FPS", curve: opened.fps, duration }]}
        range={fromZero([opened.fps])}
        unit=""
        marks={marks}
      />
    );
  }
  const heat = view === "heat";
  const [gpu, cpu] = heat
    ? [inDegrees(opened.gpu_temperature_c, fahrenheit), inDegrees(opened.cpu_temperature_c, fahrenheit)]
    : [opened.gpu_usage_pct, opened.cpu_usage_pct];
  return (
    <>
      <Chart
        label={`${heat ? "Temperatura" : "Uso"} da placa de vídeo e do processador`}
        lines={[
          { name: "Processador", curve: cpu, duration, dotted: true },
          { name: "Placa de vídeo", curve: gpu, duration },
        ]}
        range={heat ? aroundScale([gpu, cpu]) : { bottom: 0, top: 100, lines: [0, 25, 50, 75, 100] }}
        unit={heat ? (fahrenheit ? " °F" : " °C") : "%"}
        marks={marks}
      />
      <p className="chart-note">
        <LineKind dotted={false} />
        Placa de vídeo
        <LineKind dotted />
        Processador
      </p>
    </>
  );
}

function Note({ played, failed }: { played: Played; failed: (problem: string) => void }) {
  const save = (note: string) => {
    if (!DEMO) invoke("set_recording_note", { id: played.id, note }).catch((error) => failed(String(error)));
  };
  return (
    <input
      key={played.note}
      className="note"
      defaultValue={played.note}
      maxLength={60}
      placeholder="Anote o que mudou, como: gráficos no alto"
      aria-label="Anotação da gravação"
      onKeyDown={(event) => event.key === "Enter" && event.currentTarget.blur()}
      onBlur={({ target }) => target.value.trim() !== played.note && save(target.value.trim())}
    />
  );
}

export function RecordingPage(props: {
  played: Played;
  /** As partidas do mesmo jogo. */
  rows: Played[];
  fahrenheit: boolean;
  back: () => void;
  compare: (pair: Pair) => void;
}) {
  const { played, rows, fahrenheit, back, compare } = props;
  const { id, game, record_over: over } = played;
  const [view, setView] = useState<View>("frame");
  const [problem, setProblem] = useState<string | null>(null);
  const loaded = useLoaded<Opened>(String(id), async () =>
    DEMO ? (await import("./demo")).demoRecording(played) : invoke("open_recording", { id }),
  );
  const opened = loaded.data;
  const pair = pairFor(rows, id);
  const exportCsv = () => {
    setProblem(null);
    saveFile(
      `Coolhead ${game.name} ${fileDay(id)}.csv`,
      { description: "Planilha CSV", accept: { "text/csv": [".csv"] } },
      () => invoke<ArrayBuffer>("recording_csv", { id }),
    ).catch(() => setProblem("Não consegui salvar o arquivo."));
  };
  const shown = problem ?? loaded.problem;
  return (
    <>
      <header className="with-back recording-top">
        <Back back={back} />
        {played.worst.length > 0 && <Portrait worst={played.worst} size={76} />}
        <div>
          <h1 title={game.name}>{game.name}</h1>
          <p>
            {capital(when(id, new Date()))}, {playedTime(played.duration_s)}
          </p>
          <Note played={played} failed={setProblem} />
        </div>
        {over != null && (
          <p className="record-pill">
            <Icon name="ok" />
            Recorde no 1% mais lento, era {fps(over)}
          </p>
        )}
        <button type="button" className="button large" disabled={!opened} onClick={exportCsv}>
          Exportar CSV
        </button>
        <button
          type="button"
          className="button main large"
          disabled={!pair}
          title={pair ? undefined : "Grave este jogo mais uma vez para comparar."}
          onClick={() => pair && compare(pair)}
        >
          Comparar
        </button>
      </header>
      {shown && <Problem text={shown} />}
      {opened?.end === "game_closed" && (
        <Problem text="O jogo fechou no meio. A gravação ficou incompleta." />
      )}
      {opened && (
        <>
          <section className="card recording-result">
            <header>
              <dl className="three-fps">
                {(
                  [
                    ["FPS médio", opened.stats.average_fps],
                    ["1% mais lento (1% low)", opened.stats.low_1pct_fps],
                    ["0,1% mais lento (0,1% low)", opened.stats.low_01pct_fps],
                  ] as const
                ).map(([name, value]) => (
                  <div key={name}>
                    <dt>{value == null ? `${name.replace(/ \(.*/, "")}, gravação curta demais` : name}</dt>
                    <dd>{fps(value)}</dd>
                  </div>
                ))}
              </dl>
              <Pills label="O que ver no gráfico" options={VIEWS} value={view} onChange={setView} />
            </header>
            <RecordingChart opened={opened} view={view} fahrenheit={fahrenheit} />
          </section>
          <div className="recording-parts">
            {(["gpu", "cpu"] as const).map((part) => (
              <section key={part} className="card">
                <h2>
                  <Icon name={part} size={22} />
                  {part === "gpu" ? "Placa de vídeo" : "Processador"}
                </h2>
                <dl>
                  {figures(opened, part, fahrenheit).map(([name, average, max]) => (
                    <div key={name}>
                      <dt>{name}</dt>
                      <dd>
                        {average}
                        <small>{max}</small>
                      </dd>
                    </div>
                  ))}
                </dl>
              </section>
            ))}
          </div>
        </>
      )}
    </>
  );
}

const SIDES = ["Antes", "Depois"] as const;

export function ComparePage(props: {
  rows: Played[];
  pair: Pair;
  setPair: (pair: Pair) => void;
  fahrenheit: boolean;
  back: () => void;
}) {
  const { rows, pair, setPair, fahrenheit, back } = props;
  const today = new Date();
  const options = recordings(rows);
  const chosen = pair.map((id) => options.find((played) => played.id === id));
  const loaded = useLoaded<BeforeAfter>(pair.join(" "), async () =>
    DEMO
      ? (await import("./demo")).demoBeforeAfter(chosen[0]!, chosen[1]!)
      : invoke("compare_recordings", { before: pair[0], after: pair[1] }),
  );
  const result = loaded.data;
  const headline = result && headlineOf(result);
  return (
    <>
      <header className="with-back compare-top">
        <Back back={back} />
        <div>
          <h1>Antes e depois</h1>
          <p>{rows[0].game.name}</p>
        </div>
        {SIDES.map((name, side) => (
          <label key={name} className="compare-side">
            <LineKind dotted={!side} />
            <span>
              <select
                aria-label={name}
                value={pair[side]}
                onChange={(event) => setPair(choose(pair, side as 0 | 1, Number(event.target.value)))}
              >
                {options.map((played) => (
                  <option key={played.id} value={played.id}>
                    {`${name}: ${capital(when(played.id, today))}, ${playedTime(played.duration_s)}`}
                  </option>
                ))}
              </select>
              <small>{chosen[side]?.note || "Sem anotação"}</small>
            </span>
            <Icon name="abaixo" size={18} />
          </label>
        ))}
        <button
          type="button"
          className="button round"
          aria-label="Trocar de lado"
          title="Trocar de lado"
          onClick={() => setPair([pair[1], pair[0]])}
        >
          <Icon name="trocar" />
        </button>
      </header>
      {loaded.problem && <Problem text={loaded.problem} />}
      {result && headline && (
        <>
          {warnings(result).map((text) => (
            <Problem key={text} text={text} />
          ))}
          <section className="card difference">
            <div>
              <h2>FPS médio</h2>
              <p className={headline.big.length > 6 ? "gain words" : "gain"}>
                {headline.big}
                {headline.big.length <= 6 && <small>FPS</small>}
              </p>
              <p>{headline.text}</p>
            </div>
            <table>
              <thead className="hidden">
                <tr>
                  <th>Medida</th>
                  <th>Antes e depois</th>
                  <th>Diferença</th>
                </tr>
              </thead>
              <tbody>
                {rowsOf(result, fahrenheit).map((row) => (
                  <tr key={row.label}>
                    <th scope="row">{row.label}</th>
                    <td>
                      {[row.before, row.after].map((bar, side) => (
                        <div key={SIDES[side]} className={side ? "bar-row after" : "bar-row"}>
                          {bar.text !== "—" && <i style={{ width: `calc((100% - 72px) * ${bar.size})` }} />}
                          <span className="hidden">{SIDES[side]}: </span>
                          {bar.text}
                        </div>
                      ))}
                    </td>
                    <td>{row.difference}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
          <section className="card over-time">
            <header>
              <h2>FPS durante a gravação</h2>
              <p>A comparação só vale se as duas gravações forem do mesmo trecho.</p>
            </header>
            <Chart
              label="FPS das duas gravações ao longo do tempo"
              lines={[
                { name: "Antes", curve: result.before.fps, duration: result.before.duration_s, dotted: true },
                { name: "Depois", curve: result.after.fps, duration: result.after.duration_s },
              ]}
              range={aroundScale([result.before.fps, result.after.fps])}
              unit=""
            />
          </section>
        </>
      )}
    </>
  );
}
