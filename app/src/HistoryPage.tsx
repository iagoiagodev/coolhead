import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useState } from "react";
import { PART_NAMES } from "./bench";
import type { Sensors } from "./hooks";
import {
  areaPath,
  canWarn,
  csv,
  curveOf,
  dayOf,
  gamesOf,
  marks,
  METRICS,
  MINUTE,
  notices,
  parse,
  PERIODS,
  since,
  summary,
  type Metric,
  type Period,
} from "./history";
import { format, HOUR, mainGpu, toPoint } from "./logic";
import { Icon, Pills } from "./parts";
import { hour } from "./played";
import { aroundScale, curvePath, HEIGHT, heightOf, inDegrees, scale, WIDTH } from "./recording";
import { fileDay, saveFile } from "./saveFile";
import { Problem } from "./TweaksParts";
import { DEMO } from "./useBench";
import type { SessionList } from "./useSessions";

const OPTIONS = (Object.keys(PERIODS) as Period[]).map((id) => [id, PERIODS[id].name] as const);
const PERCENT = { bottom: 0, top: 100, lines: [0, 25, 50, 75, 100] };

interface Loaded {
  period: Period;
  /** Quando foi lido: é a ponta direita do gráfico. */
  at: number;
  text?: string;
}
const read = async (period: Period): Promise<string> => {
  const { hours } = PERIODS[period];
  if (DEMO) {
    const state = new URLSearchParams(location.search).get("historico") ?? "cheio";
    return (await import("./demo")).demoHistory(state, hours);
  }
  return new TextDecoder().decode(await invoke<ArrayBuffer>("read_history", { hours }));
};

/** Lê de novo a cada ponto novo do gráfico, só com a janela aberta. */
function useHistory(period: Period): Loaded | null {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  useEffect(() => {
    let current = true;
    let last = 0;
    const load = () => {
      last = Date.now();
      read(period).then(
        (text) => current && setLoaded({ period, at: Date.now(), text }),
        () => current && setLoaded({ period, at: Date.now() }),
      );
    };
    const check = () => {
      if (!document.hidden && Date.now() - last >= PERIODS[period].step * MINUTE) load();
    };
    load();
    const timer = setInterval(check, MINUTE / 6);
    document.addEventListener("visibilitychange", check);
    return () => {
      current = false;
      clearInterval(timer);
      document.removeEventListener("visibilitychange", check);
    };
  }, [period]);
  return loaded?.period === period ? loaded : null;
}

export function HistoryPage(props: { sensors: Sensors; sessions: SessionList; fahrenheit: boolean }) {
  const { sensors, sessions, fahrenheit } = props;
  const [metric, setMetric] = useState<Metric>("gpuTemp");
  const [period, setPeriod] = useState<Period>("dia");
  const [unsaved, setUnsaved] = useState(false);
  const loaded = useHistory(period);
  const { hours, step, last } = PERIODS[period];
  const { data } = sensors;
  const gpu = data ? (mainGpu(data)?.id ?? null) : undefined;
  const to = loaded?.at ?? 0;
  const from = to - hours * HOUR;
  const minutes = useMemo(
    () => (loaded?.text == null || gpu === undefined ? null : parse(loaded.text, gpu, from)),
    [loaded, gpu, from],
  );
  const { info } = sessions;
  const list = useMemo(
    () => (minutes ? notices(minutes, gamesOf(info, to), to) : []),
    [minutes, info, to],
  );
  const { name, unit } = METRICS.find(({ id }) => id === metric)!;
  const text = (value: number | null) => format(value, unit, fahrenheit);
  const heat = unit === "temp";
  const facts = useMemo(() => minutes && summary(minutes, metric), [minutes, metric]);
  const curve = useMemo(() => {
    const line = minutes ? curveOf(minutes, metric, from, to, step) : [];
    return heat ? inDegrees(line, fahrenheit) : line;
  }, [minutes, metric, from, to, step, heat, fahrenheit]);
  const range = heat ? aroundScale([curve]) : curve.some(([, value]) => value != null) ? PERCENT : null;
  // Uma temperatura quase parada não pode parecer uma montanha.
  const shown = range && heat && range.top - range.bottom < 20 ? scale(range.bottom - 5, range.top + 5) : range;
  const duration = (to - from) / 1000;
  const now = data && !sensors.failed ? toPoint(data)[metric] : null;
  const start = minutes && since(minutes, from, period);
  const note = [step > 1 && `Cada ponto é a média de ${step === 60 ? "1 hora" : `${step} minutos`}.`, start]
    .filter(Boolean)
    .join(" ");
  const save = () => {
    setUnsaved(false);
    saveFile(
      `Coolhead ${last.replace(/^\S+ /, "")} ${fileDay(Date.now())}.csv`,
      { description: "Planilha CSV", accept: { "text/csv": [".csv"] } },
      async () => new Blob([csv(parse(await read(period), gpu ?? null, Date.now() - hours * HOUR))]),
    ).catch(() => setUnsaved(true));
  };
  return (
    <div className="page history-page">
      <header>
        <h1 className="hidden">Histórico</h1>
        <nav className="page-tabs" aria-label="O que ver">
          {METRICS.map(({ id, name }) => (
            <button
              key={id}
              type="button"
              aria-current={metric === id ? "page" : undefined}
              onClick={() => setMetric(id)}
            >
              {name}
            </button>
          ))}
        </nav>
        <Pills label="Período" options={OPTIONS} value={period} onChange={setPeriod} />
      </header>
      {unsaved && <Problem text="Não consegui salvar o arquivo." />}
      <section className="card history-chart">
        <dl>
          {(
            [
              ["Agora", now],
              ["Média", facts?.average ?? null],
              ["Menor", facts?.min ?? null],
              ["Maior", facts?.max ?? null],
            ] as const
          ).map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{text(value)}</dd>
            </div>
          ))}
        </dl>
        {shown ? (
          <div className="recording-chart">
            <div className="curves">
              <svg
                viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
                preserveAspectRatio="none"
                role="img"
                aria-label={`${name}, ${last}`}
              >
                <path
                  className="grid"
                  d={shown.lines.map((value) => `M0 ${heightOf(value, shown)}H${WIDTH}`).join("")}
                />
                <path className="area" d={areaPath(curve, duration, shown)} />
                <path className="curve" d={curvePath(curve, duration, shown)} />
              </svg>
            </div>
            <div className="levels" aria-hidden="true">
              {shown.lines.map((value) => (
                <span key={value} style={{ top: `${heightOf(value, shown)}%` }}>
                  {value}
                  {heat ? (fahrenheit ? " °F" : " °C") : "%"}
                </span>
              ))}
            </div>
            <div className="times" aria-hidden="true">
              {marks(from, to, period).map(({ at, text }) => (
                <span key={at} style={{ left: `${(at / (to - from)) * 100}%` }}>
                  {text}
                </span>
              ))}
            </div>
          </div>
        ) : (
          <p className="no-curve">
            {!loaded || (loaded.text != null && !minutes)
              ? "Lendo o histórico"
              : loaded.text == null
                ? "Não consegui ler o histórico."
                : "Nenhuma leitura guardada neste período."}
          </p>
        )}
        {shown && note && <p className="chart-note">{note}</p>}
      </section>
      <div className="history-end">
        <section className="card notices" aria-label="Avisos de temperatura">
          {list.length ? (
            <ol>
              {list.map(({ at, part, kind, celsius, text }) => (
                <li key={`${part}${kind}${at}`} className={kind}>
                  <Icon name={kind === "hot" ? "atencao" : "ok"} size={22} />
                  <time dateTime={new Date(at).toISOString()}>
                    {hours > 24 && <small>{dayOf(at)}</small>}
                    {hour(at)}
                  </time>
                  <div>
                    <p>
                      {PART_NAMES[part]} {kind === "hot" ? "chegou a" : "voltou a"}{" "}
                      {format(celsius, "temp", fahrenheit)}
                    </p>
                    <p title={text}>{text}</p>
                  </div>
                </li>
              ))}
            </ol>
          ) : (
            <p className="quiet">
              {minutes && canWarn(minutes)
                ? "Nenhuma temperatura lida chegou perto do limite neste período."
                : "Aqui aparece quando uma peça chega perto do limite de temperatura."}
            </p>
          )}
        </section>
        <section className="card export">
          <div>
            <h2>Exportar {last}</h2>
            <p>Arquivo CSV, abre no Excel</p>
            <p>O Coolhead guarda 30 dias, só neste PC</p>
          </div>
          <button type="button" className="button main large" disabled={!minutes?.length} onClick={save}>
            Exportar CSV
          </button>
        </section>
      </div>
    </div>
  );
}
