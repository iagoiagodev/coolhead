import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  axis,
  bestText,
  capital,
  change,
  changeSentence,
  changeText,
  chartPath,
  chartTop,
  details,
  deviceName,
  duration,
  duringTest,
  EMPTY_LABELS,
  endText,
  headline,
  HEADLINES,
  history,
  isRecord,
  liveFrames,
  liveValue,
  measures,
  PART_NAMES,
  PARTS,
  portrait,
  progress,
  remaining,
  savedFrames,
  sensorText,
  TESTING,
  when,
  type Detail,
  type FrameTimes,
  type Outcome,
  type Run,
  type Sensor,
  type TestPart,
} from "./bench";
import { useSize, type Sensors } from "./hooks";
import { Cunha, Icon, type IconName } from "./parts";
import { savePortrait } from "./portrait";
import { DEMO, type Bench, type BenchInfo } from "./useBench";

const ICONS: Record<TestPart, IconName> = { cpu: "cpu", gpu: "gpu", memory: "ram", disk: "disco" };
/** O teste entrega uns 100 pontos de gráfico. */
const LIVE_SLOTS = 100;

/** Quanto a tela do teste fica depois do fim: a Cunha come o último pedaço da barra. */
const ENDING_MS = 380;

/** O teste que acabou de terminar, enquanto a tela dele se despede. */
function useEnding(info: BenchInfo | null) {
  const last = useRef<Run | null>(null);
  const [ending, setEnding] = useState<Run | null>(null);
  const run = info?.view.run ?? null;
  const finished = info?.view.end?.kind === "finished";
  useLayoutEffect(() => {
    if (run) last.current = run;
    else if (last.current) {
      if (finished && document.documentElement.dataset.movimento === "sim") setEnding(last.current);
      last.current = null;
    }
  }, [run, finished]);
  useEffect(() => {
    if (!ending) return;
    const timer = setTimeout(() => setEnding(null), ENDING_MS);
    return () => clearTimeout(timer);
  }, [ending]);
  return ending;
}

export function TestsPage(props: { bench: Bench; sensors: Sensors; fahrenheit: boolean }) {
  const { bench, sensors, fahrenheit } = props;
  const [open, setOpen] = useState<TestPart | null>(
    () => (DEMO && (new URLSearchParams(location.search).get("peca") as TestPart | null)) || null,
  );
  const [asking, setAsking] = useState<readonly TestPart[] | null>(null);
  const { info } = bench;
  const ending = useEnding(info);
  /** O resultado que ainda não foi visto entra com o placar girando. */
  const [seenId, setSeenId] = useState<number | null>(null);
  const running = info?.view.run;
  const newest = info?.results[0]?.id ?? 0;
  useEffect(() => {
    if (running) setSeenId(newest);
  }, [running, newest]);
  if (!info) {
    return (
      <div className="page tests">
        <header>
          <h1>Testes de desempenho</h1>
        </header>
        {bench.problem && <Problem text={bench.problem} />}
      </div>
    );
  }
  const seen = open ? history(info.results, open) : [];
  const shared = { bench, info, fahrenheit, ask: setAsking };
  return (
    <div className="page tests">
      {info.view.run ? (
        <Running {...shared} run={info.view.run} />
      ) : ending ? (
        <Running {...shared} run={ending} ended />
      ) : open && seen.length ? (
        <Result
          {...shared}
          part={open}
          results={seen}
          fresh={seenId != null && seen[0].id > seenId}
          back={() => {
            setSeenId(null);
            setOpen(null);
          }}
        />
      ) : (
        <List {...shared} open={setOpen} />
      )}
      {asking && (
        <Warning
          blind={asking.includes("cpu") && sensors.data?.cpu.temperature_c == null}
          close={() => setAsking(null)}
          start={() => {
            setAsking(null);
            setOpen(asking.length === 1 ? asking[0] : null);
            void bench.start(asking);
          }}
        />
      )}
    </div>
  );
}

interface Shared {
  bench: Bench;
  info: BenchInfo;
  fahrenheit: boolean;
  ask: (parts: readonly TestPart[]) => void;
}

const Problem = ({ text }: { text: string }) => (
  <p className="notice atencao" role="alert">
    <Icon name="atencao" />
    {text}
  </p>
);

function Notices({ bench, info }: Pick<Shared, "bench" | "info">) {
  const text = bench.problem ?? endText(info.view.end);
  return text && <Problem text={text} />;
}

function List({ bench, info, fahrenheit, ask, open }: Shared & { open: (part: TestPart) => void }) {
  const today = new Date();
  const total = info.seconds.reduce((sum, [, seconds]) => sum + seconds, 0);
  const newest = info.results[0];
  const before = newest && history(info.results, newest.part)[1];
  return (
    <>
      <header>
        <div>
          <h1>Testes de desempenho</h1>
          <p>
            {newest
              ? `Último teste: ${when(newest.id, today)}.${before ? ` Comparado com ${when(before.id, today)}.` : ""}`
              : `Nenhum teste ainda. O primeiro leva cerca de ${duration(total)} e vira a sua marca para comparar.`}
          </p>
        </div>
        <button type="button" className="button main large" onClick={() => ask(PARTS)}>
          Testar tudo, {duration(total)}
        </button>
      </header>
      <Notices bench={bench} info={info} />
      <ul className="card results">
        {PARTS.map((part) => {
          const [now, old] = history(info.results, part);
          const name = deviceName(
            part,
            now?.pc ?? bench.pc?.pc,
            now ? now.device : part === "disk" ? bench.pc?.disk : null,
          );
          const [top, bottom] = now ? duringTest(now, fahrenheit) : ["—", "Ainda não testado"];
          return (
            <li key={part}>
              <Icon name={ICONS[part]} size={24} />
              <div className="who">
                <h2>{PART_NAMES[part]}</h2>
                <small title={name}>{name}</small>
              </div>
              {(now ? measures(now) : EMPTY_LABELS[part]).map((item) =>
                typeof item === "string" ? (
                  <Measured key={item} label={item} text="—" />
                ) : (
                  <Measured key={item.label} {...item} />
                ),
              )}
              <div className="during">
                <b>{top}</b>
                <small>{bottom}</small>
              </div>
              <span
                className={now && change(now, old).kind.match(/more|less/) ? "change" : "change quiet"}
              >
                {now && changeText(now, old)}
              </span>
              <button
                type="button"
                className="button round"
                aria-label={`Histórico: ${PART_NAMES[part]}`}
                title="Histórico"
                disabled={!now}
                onClick={() => open(part)}
              >
                <Icon name="historico" />
              </button>
              <button
                type="button"
                className="button"
                aria-label={`Testar: ${PART_NAMES[part]}`}
                onClick={() => ask([part])}
              >
                Testar
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}

const Measured = (props: { label: string; text: string; unit?: string }) => (
  <div className="measured">
    <p>
      <b>{props.text}</b> {props.unit}
    </p>
    <small>{props.label}</small>
  </div>
);

/** O que fazer antes de um teste pesado. O pedido da IA mostra o mesmo. */
export const HeavyNotes = ({ blind }: { blind: boolean }) => (
  <>
      <ul>
        {["Salve o que estiver aberto", "Feche jogos e programas pesados", "No notebook, ligue na tomada"].map(
          (text) => (
            <li key={text}>
              <Icon name="ok" />
              {text}
            </li>
          ),
        )}
      </ul>
      {blind && (
        <p className="blind">
          <Icon name="atencao" />
          Sem a temperatura do processador, o Coolhead não para o teste se ele esquentar. A proteção é
          a do próprio processador.
        </p>
      )}
  </>
);

function Warning(props: { blind: boolean; close: () => void; start: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} className="heavy" aria-labelledby="aviso" onClose={props.close}>
      <div>
        <h2 id="aviso">O teste usa o PC no máximo</h2>
        <p>As ventoinhas aceleram e os outros programas ficam lentos até o teste terminar.</p>
      </div>
      <HeavyNotes blind={props.blind} />
      <small>Dá para parar quando quiser. O resultado só é salvo se o teste terminar.</small>
      <footer>
        <button type="button" className="button large" onClick={props.close}>
          Agora não
        </button>
        <button type="button" className="button main large" onClick={props.start}>
          Começar
        </button>
      </footer>
    </dialog>
  );
}

function Running({ bench, info, run, fahrenheit, ended }: Shared & { run: Run; ended?: boolean }) {
  const { part, seconds } = run.queue[run.current];
  const old = history(info.results, part)[0];
  const live = liveValue(run);
  const elapsed = ended ? run.total_s : Math.min(run.elapsed_s, run.total_s);
  const done = elapsed / run.total_s;
  const before = run.queue.slice(0, run.current).reduce((sum, item) => sum + item.seconds, 0);
  const name = deviceName(part, bench.pc?.pc, part === "disk" ? bench.pc?.disk : null);
  const left = remaining(run.total_s - run.elapsed_s);
  const sensor = (
    label: string,
    kind: Parameters<typeof sensorText>[0],
    { now, range }: Sensor,
  ): Detail => {
    const show = (value: number | null | undefined) => sensorText(kind, value, part, fahrenheit);
    if (now == null) return [label, "—", part === "memory" ? "Sem sensor" : "Sem leitura"];
    if (kind === "temperature") return [label, show(now), `Máxima ${show(range?.max)}`];
    return [label, show(now), range ? `Média ${show(range.average)}` : ""];
  };
  const rows = [sensor("Temperatura", "temperature", run.temperature_c)];
  if (part === "cpu" || part === "gpu") {
    rows.push(sensor("Clock", "clock", run.clock_mhz), sensor("Consumo", "power", run.power_w));
  }
  if (part === "gpu") rows.push(sensor("Ventoinha", "fan", run.fan_pct));
  return (
    <>
      <header>
        <div>
          <h1>{ended ? "Teste completo" : TESTING[part]}</h1>
          <p>
            {name && (part === "gpu" && !ended ? `${name}, cena 3D em 1920x1080. ` : `${name}. `)}
            {ended
              ? run.queue.length > 1
                ? `${run.queue.length} testes salvos no histórico.`
                : "Abrindo o resultado."
              : run.queue.length > 1
              ? `Teste ${run.current + 1} de ${run.queue.length}, ${left}.`
              : `${capital(left)}.`}
          </p>
        </div>
        {!ended && (
          <button type="button" className="button large" onClick={() => void bench.stop()}>
            Parar teste
          </button>
        )}
      </header>
      <div className="panels">
        <Panel
          part={part}
          text={live.text}
          unit={live.unit}
          title="Agora"
          about={live.about}
          frames={part === "gpu" ? liveFrames(run) : null}
          now={{ name: "Agora", values: run.chart, slots: LIVE_SLOTS }}
          old={old}
          rows={rows}
        />
        <section className="card progress">
          <h2>{ended ? `Terminou em ${duration(elapsed)}` : progress(elapsed, run.total_s)}</h2>
          <div
            className={`advance ${ended ? "ended" : ""}`}
            role="progressbar"
            aria-label="Andamento do teste"
            aria-valuenow={Math.round(done * 100)}
            style={{ "--feito": done } as CSSProperties}
          >
            <Cunha size={24} />
          </div>
          <ul>
            {run.queue.map((item, index) => {
              const score = item.score && headline(item.score);
              const done = ended || score;
              const active = index === run.current && !done;
              const previous = index - 1 === run.current ? "deste" : AFTER[run.queue[index - 1]?.part];
              return (
                <li key={item.part} className={done || active ? "" : "waiting"}>
                  <Icon name={done ? "ok" : ICONS[item.part]} size={24} />
                  <div>
                    <b>{PART_NAMES[item.part]}</b>
                    <small>
                      {done
                        ? `Terminou em ${duration(item.seconds)}`
                        : active
                          ? "Testando agora"
                          : `Depois ${previous}`}
                    </small>
                  </div>
                  <small className={score ? "score" : ""}>
                    {done
                      ? score && `${score.text} ${score.unit}`
                      : active
                        ? capital(remaining(before + seconds - run.elapsed_s))
                        : duration(item.seconds)}
                  </small>
                </li>
              );
            })}
          </ul>
          <small>
            Se uma peça chegar no limite de temperatura dela, o teste para sozinho. Se parar antes do
            fim, nada é salvo.
          </small>
        </section>
      </div>
    </>
  );
}

const AFTER: Record<TestPart, string> = {
  cpu: "do processador",
  gpu: "da placa de vídeo",
  memory: "da memória",
  disk: "do disco",
};

const Seal = () => (
  <span className="seal">
    <Cunha size={16} mouth="open" />
    Recorde
  </span>
);

export function Portrait({ worst, size }: { worst: number[]; size: number }) {
  const drawing = portrait(worst, size);
  if (!drawing) return null;
  return (
    <svg className="portrait" width={size} height={size} viewBox="0 0 100 100" aria-hidden="true">
      <g strokeWidth={drawing.stroke}>
        <path d={drawing.normal} />
        <path className="slow" d={drawing.slow} />
      </g>
    </svg>
  );
}

/** Número que gira até o valor. Só entra assim quando o teste acabou de terminar. */
function Rolling({ text }: { text: string }) {
  return (
    <span className="rolling">
      <span className="hidden">{text}</span>
      <span aria-hidden="true">
        {[...text].map((letter, index) =>
          /\d/.test(letter) ? (
            <i key={index} style={{ "--algarismo": -letter } as CSSProperties}>
              {[..."0123456789"].map((digit) => (
                <span key={digit}>{digit}</span>
              ))}
            </i>
          ) : (
            letter
          ),
        )}
      </span>
    </span>
  );
}

function Result(
  props: Shared & { part: TestPart; results: Outcome[]; fresh: boolean; back: () => void },
) {
  const { bench, info, fahrenheit, part, results, fresh } = props;
  const [problem, setProblem] = useState<string | null>(null);
  const today = new Date();
  const [now, old] = results;
  const main = headline(now);
  const name = deviceName(part, now.pc, now.device);
  const record = isRecord(now, results);
  const portraits = results.some((result) => result.worst.length);
  return (
    <>
      <header>
        <button type="button" className="button round" aria-label="Voltar" title="Voltar" onClick={props.back}>
          <Icon name="voltar" />
        </button>
        <div>
          <h1>{PART_NAMES[part]}</h1>
          <p>
            {name && `${name}. `}
            {HEADLINES[part].about}, {when(now.id, today).replace(", ", " às ")}.
          </p>
        </div>
        {now.worst.length > 0 && (
          <button
            type="button"
            className="button large"
            onClick={() => {
              setProblem(null);
              savePortrait(now, record).catch(() => setProblem("Não consegui salvar a imagem."));
            }}
          >
            Salvar retrato
          </button>
        )}
        <button type="button" className="button main large" onClick={() => props.ask([part])}>
          Testar de novo
        </button>
      </header>
      <Notices bench={bench} info={info} />
      {problem && <Problem text={problem} />}
      <div className={fresh ? "panels fresh" : "panels"}>
        <Panel
          part={part}
          text={fresh ? <Rolling text={main.text} /> : main.text}
          unit={main.unit}
          title={changeSentence(now, old, today)}
          about={bestText(now, results)}
          seal={record && <Seal />}
          portrait={<Portrait worst={now.worst} size={136} />}
          frames={savedFrames(now)}
          now={{ name: capital(when(now.id, today)), values: now.chart, slots: now.chart.length }}
          old={old}
          rows={details(now, old, fahrenheit)}
        />
        <section className="card history">
          <header>
            <h2>Histórico</h2>
            <small>{HEADLINES[part].history}</small>
          </header>
          <ol>
            {results.map((result) => {
              return (
                <li key={result.id}>
                  {portraits && (
                    <div className="small-portrait">
                      <Portrait worst={result.worst} size={56} />
                    </div>
                  )}
                  <div>
                    <p>
                      <b>{capital(when(result.id, today))}</b>
                      {isRecord(result, results) && (
                        <span className="small-seal">
                          <Cunha size={12} mouth="open" />
                          Recorde
                        </span>
                      )}
                    </p>
                    <Note result={result} save={(note) => void bench.setNote(result, note)} />
                  </div>
                  <b className="number">{headline(result).text}</b>
                </li>
              );
            })}
          </ol>
        </section>
      </div>
    </>
  );
}

function Note({ result, save }: { result: Outcome; save: (note: string) => void }) {
  return (
    <input
      key={result.note}
      className="note"
      defaultValue={result.note}
      maxLength={80}
      placeholder="Sem mudança anotada"
      aria-label={`Anotação do teste de ${when(result.id, new Date())}`}
      onKeyDown={(event) => event.key === "Enter" && event.currentTarget.blur()}
      onBlur={({ target }) => target.value.trim() !== result.note && save(target.value)}
    />
  );
}

/** O número grande, o gráfico e as leituras. Igual durante e depois do teste. */
function Panel(props: {
  part: TestPart;
  text: ReactNode;
  unit: string;
  title: string;
  about: string;
  seal?: ReactNode;
  /** Só no resultado, que põe o texto do lado do número. */
  portrait?: ReactNode;
  /** Tempo por quadro em ms. Só na placa de vídeo. */
  frames: FrameTimes | null;
  now: { name: string; values: number[]; slots: number };
  old: Outcome | undefined;
  rows: Detail[];
}) {
  const { part, now, old, rows, frames } = props;
  const [ref, { width, height }] = useSize<SVGSVGElement>();
  const past = old?.chart ?? [];
  const top = chartTop([...now.values, ...past]);
  // Um respiro para o traço não ser cortado nas pontas.
  const plot = { width, height: Math.max(0, height - 14) };
  const running = props.portrait === undefined;
  const line = (values: number[], slots: number) =>
    chartPath(values, slots, top, plot.width, plot.height);
  return (
    <section className="card panel-test">
      <div className={running ? "headline" : "headline done"}>
        <p>
          <b>{props.text}</b> {props.unit}
        </p>
        {running && frames ? (
          <div className="frames">
            {frames.items.map(([label, value]) => (
              <p key={label}>
                {label} <b>{value}</b>
              </p>
            ))}
            {frames.missing && <small>{frames.missing}</small>}
          </div>
        ) : (
          <div>
            {props.seal}
            <h2>{props.title}</h2>
            <small>{props.about}</small>
          </div>
        )}
        {props.portrait}
      </div>
      <figure>
        <figcaption>
          <b>{HEADLINES[part].chart}</b>
          <span>
            {!running &&
              frames?.items.map(([label, value]) => (
                <small key={label}>
                  {label} <b>{value}</b>
                </small>
              ))}
            {!running && frames?.missing && <small>{frames.missing}</small>}
          </span>
          <small>
            <i /> {now.name}
          </small>
          {old && (
            <small className="old">
              <i /> {capital(when(old.id, new Date()))}
            </small>
          )}
        </figcaption>
        <div className="plot">
          <div className="scale" aria-hidden="true">
            {[top, top / 2, 0].map((value) => (
              <span key={value}>{axis(value, part)}</span>
            ))}
          </div>
          <svg ref={ref} aria-hidden="true">
            <g transform="translate(0 7)">
              {[0, 0.5, 1].map((at) => (
                <path key={at} className="grid" d={`M0 ${at * plot.height}h${plot.width}`} />
              ))}
              <path className="old" d={line(past, past.length)} />
              <path className="now" d={line(now.values, now.slots)} />
            </g>
          </svg>
        </div>
      </figure>
      <dl>
        {rows.map(([label, value, note]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>
              {value}
              <small>{note}</small>
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
