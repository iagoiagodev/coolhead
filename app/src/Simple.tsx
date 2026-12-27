import { useSize, type Sensors } from "./hooks";
import {
  busiestDisk,
  degrees,
  effort,
  format,
  HOUR,
  mainGpu,
  summarize,
  trace,
  type Reading,
} from "./logic";
import { Curve, Icon, type IconName } from "./parts";

const GB = 1024 ** 3;
/** Onde fica o "Agora" na largura da tela. */
const NOW = 0.88;
/** Faixa de temperatura desenhada na curva, em °C. */
const COLD = 22;
const HOT = 102;

export function Simple({ sensors, fahrenheit }: { sensors: Sensors; fahrenheit: boolean }) {
  const { data, points, failed } = sensors;
  const summary = summarize(data, points, failed);
  const loading = summary.state === "carregando";
  const live = failed ? null : data;
  const gpu = live && mainGpu(live);
  const temperature = gpu?.temperature_c;
  const last = live ? points.at(-1) : undefined;
  const memory = live?.memory;
  const disk = live && busiestDisk(live);

  const cards: [IconName, string, Reading | undefined, string][] = [
    ["cpu", "Processador", last?.cpuUse, effort(last?.cpuUse ?? null)],
    ["gpu", "Placa de vídeo", last?.gpuUse, effort(last?.gpuUse ?? null)],
    [
      "ram",
      "Memória",
      last?.memUse,
      memory?.total_bytes
        ? `${format(memory.used_bytes / GB, "gb", false, true)} de ${Math.round(memory.total_bytes / GB)} GB em uso`
        : "Sem leitura",
    ],
    ["disco", "Disco", disk, effort(disk)],
  ];

  return (
    <div className={`simple ${summary.state}`}>
      <section className="hero">
        <div>
          <h2>Placa de vídeo agora</h2>
          {loading ? (
            <div className="skeleton big" />
          ) : (
            <p className="temperature">
              {temperature == null ? "—" : degrees(temperature, fahrenheit)}
              {temperature != null && (
                <>
                  <svg viewBox="0 0 52 96" aria-hidden="true">
                    <circle cx="26" cy="64" r="19" />
                  </svg>
                  <span className="hidden">{fahrenheit ? "graus Fahrenheit" : "graus Celsius"}</span>
                </>
              )}
            </p>
          )}
        </div>
        <div className="summary">
          <p className="status" role="status">
            <Icon name={loading ? "testes" : (summary.state as IconName)} size={24} />
            {summary.status}
          </p>
          <h1>
            {summary.title[0]}
            <br />
            {summary.title[1]}
          </h1>
          <p>{summary.hint}</p>
        </div>
      </section>
      <LastHour sensors={sensors} live={temperature != null} />
      <section className="cards">
        {cards.map(([icon, name, value, note]) => (
          <div key={name}>
            <h3>
              <Icon name={icon} />
              {name}
            </h3>
            {loading ? (
              <>
                <div className="skeleton value" />
                <div className="skeleton note" />
              </>
            ) : (
              <>
                <p className="value">{format(value, "pct")}</p>
                <p className="note">{note}</p>
              </>
            )}
          </div>
        ))}
      </section>
    </div>
  );
}

function LastHour({ sensors, live }: { sensors: Sensors; live: boolean }) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const now = width * NOW;
  const base = height * 0.8;
  const toY = (celsius: number) => {
    const level = Math.min(1, Math.max(0, (celsius - COLD) / (HOT - COLD)));
    return base - level * (base - 12);
  };
  const line = trace(live ? sensors.points : [], (point) => point.gpuTemp, HOUR, now, toY);
  const start = line.parts[0]?.[0];
  const middle = height * 0.48;

  return (
    <section className="hour" ref={ref} aria-label="Temperatura da placa de vídeo na última hora">
      <svg width={width} height={height} aria-hidden="true">
        <defs>
          <linearGradient id="fade" x1="0" y1="0" x2="0" y2="1">
            <stop className="top" />
            <stop className="bottom" offset="1" />
          </linearGradient>
        </defs>
        {/* Tracejado: ainda não havia leitura aqui. */}
        {!line.last && <path className="empty" d={`M0 ${middle}H${width}`} />}
        {start && start[0] > 12 && (
          <path className="empty" d={`M0 ${start[1]}H${start[0] - 8}`} />
        )}
        <Curve line={line} floor={height} />
        {line.last && (
          <>
            <path className="guide" d={`M${now} ${line.last[1] + 20}V${height * 0.79}`} />
            <circle className="halo" cx={now} cy={line.last[1]} r="13" />
            <circle className="dot" cx={now} cy={line.last[1]} r="6.5" />
          </>
        )}
      </svg>
      <span style={{ left: "var(--inside)" }}>Há 1 hora</span>
      <span className="centre" style={{ left: `${NOW * 50}%` }}>
        Há 30 min
      </span>
      <strong className="centre" style={{ left: `${NOW * 100}%` }}>
        Agora
      </strong>
    </section>
  );
}
