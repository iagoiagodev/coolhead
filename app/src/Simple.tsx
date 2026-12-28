import { useId, type CSSProperties } from "react";
import { useSize, useSlide, type Sensors } from "./hooks";
import {
  busiestDisk,
  degrees,
  diskLabel,
  format,
  gb,
  HOUR,
  mainGpu,
  mb,
  partStatus,
  peak,
  sum,
  trace,
  type Part,
  type Point,
  type Reading,
  type State,
} from "./logic";
import { Counter, Cunha, Curve, Digits, Eaten, Icon, STATE_ICONS, type IconName } from "./parts";
import { TurnOn } from "./TurnOn";

/** Onde fica o "Agora" na largura da tela. */
const NOW = 0.86;
/** Diâmetro das Cunhas do gráfico. */
const SIZE: Record<Part, number> = { cpu: 16, gpu: 22 };
/** Faixa de temperatura desenhada na curva, em °C. */
const COLD = 22;
const HOT = 102;
/** Distância mínima entre os nomes das duas linhas. */
const LABEL_GAP = 24;

const NAMES: Record<Part, string> = { cpu: "Processador", gpu: "Placa de vídeo" };
const PICK: Record<Part, (point: Point) => Reading> = {
  cpu: (point) => point.cpuTemp,
  gpu: (point) => point.gpuTemp,
};
const USE: Record<Part, (point: Point) => Reading> = {
  cpu: (point) => point.cpuUse,
  gpu: (point) => point.gpuUse,
};
/** O mesmo recuo de `--inside`, em style.css. */
const inside = (width: number) => 1.6 * Math.min(40, Math.max(24, 24 + (width - 960) * 0.05));

export function Simple(props: {
  sensors: Sensors;
  fahrenheit: boolean;
  openSensors: () => void;
}) {
  const { sensors, fahrenheit } = props;
  const { data, points, failed } = sensors;
  const loading = !data && !failed;
  const live = failed ? null : data;
  const last = live ? points.at(-1) : undefined;
  const gpu = live && mainGpu(live);
  const disk = live && busiestDisk(live);
  const size = (used: Reading | undefined, total: Reading | undefined, suffix: string) =>
    used == null || !total
      ? "Sem leitura"
      : `${format(gb(used), "gb", false, true)} de ${Math.round(gb(total)!)} GB${suffix}`;

  const videoMemory = gpu?.vram_total_bytes
    ? size(gpu.vram_used_bytes, gpu.vram_total_bytes, " de vídeo")
    : gpu?.integrated
      ? "Usa a memória do PC"
      : "Sem leitura";
  const cards: [IconName, string, Reading | undefined, string][] = [
    ["cpu", "Uso do processador", last?.cpuUse, ghz(live?.cpu.clock_mhz)],
    [
      "gpu",
      "Uso da placa de vídeo",
      last?.gpuUse,
      videoMemory,
    ],
    ["ram", "Memória em uso", last?.memUse, size(live?.memory.used_bytes, live?.memory.total_bytes, "")],
    [
      "disco",
      "Atividade do disco",
      disk?.active_pct,
      disk
        ? `${diskLabel(disk.name).replace(/^(?!Disco)/, "Disco ")}, ${format(mb(sum([disk.read_bytes_per_s, disk.write_bytes_per_s])), "mbs")}`
        : "Sem leitura",
    ],
  ];

  return (
    <div className="simple">
      <section className="hero">
        <Temperature part="cpu" sensors={sensors} fahrenheit={fahrenheit} />
        <Temperature part="gpu" sensors={sensors} fahrenheit={fahrenheit} />
      </section>
      <LastHour
        points={live ? points : []}
        gpuState={partStatus("gpu", data, points, failed).state}
      />
      <section className="cards">
        {cards.map(([icon, name, value, note]) => (
          <div key={name}>
            <h3>
              <Icon name={icon} size={18} />
              {name}
            </h3>
            {loading ? (
              <>
                <div className="skeleton value" />
                <div className="skeleton note" />
              </>
            ) : (
              <>
                <p className="value">
                  <Digits text={format(value, "pct")} />
                </p>
                <p className="note">{note}</p>
              </>
            )}
          </div>
        ))}
      </section>
      <Counter sensors={sensors} open={props.openSensors} />
    </div>
  );
}

const ghz = (mhz: Reading | undefined) =>
  mhz == null
    ? "Sem leitura"
    : `${(mhz / 1000).toLocaleString("pt-BR", { minimumFractionDigits: 1, maximumFractionDigits: 1 })} GHz`;

function Temperature(props: { part: Part; sensors: Sensors; fahrenheit: boolean }) {
  const { part, fahrenheit } = props;
  const { data, points, failed } = props.sensors;
  const status = partStatus(part, data, points, failed);
  const now = failed || !data ? null : PICK[part](points.at(-1)!);
  const top = now == null ? null : peak(points, PICK[part]);

  return (
    <div className={`part ${status.state}`}>
      <h2>
        <Icon name={part} />
        {NAMES[part]}
      </h2>
      <div className="reading">
        {status.state === "carregando" ? (
          <div className="skeleton big" />
        ) : (
          now != null && (
            <p className="temperature">
              <Digits text={String(degrees(now, fahrenheit))} />
              <svg viewBox="0 0 52 96" aria-hidden="true">
                <circle cx="26" cy="64" r="19" />
              </svg>
              {/* 127° sem a letra parece superaquecimento. */}
              {fahrenheit && (
                <span className="unit" aria-hidden="true">
                  F
                </span>
              )}
              <span className="hidden">{fahrenheit ? "graus Fahrenheit" : "graus Celsius"}</span>
            </p>
          )
        )}
        <div className="status">
          <p className="word" role="status">
            <Icon key={status.state} name={STATE_ICONS[status.state]} size={20} />
            {status.word}
          </p>
          {status.canTurnOn ? (
            <TurnOn note={status.note} />
          ) : (
            <p>
              {status.note ??
                (top && `Máxima ${top.period}: ${degrees(top.value, fahrenheit)}°${fahrenheit ? "F" : ""}`)}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}

function LastHour({ points, gpuState }: { points: Point[]; gpuState: State }) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const id = useId();
  const now = width * NOW;
  // A Cunha fica parada aqui, em cima de "Há 1 hora".
  const column = inside(width) + SIZE.gpu / 2;
  const base = height * 0.8;
  const toY = (celsius: number) => {
    const level = Math.min(1, Math.max(0, (celsius - COLD) / (HOT - COLD)));
    return base - level * (base - 12);
  };
  const lines = (["cpu", "gpu"] as const).map((part) => {
    const line = trace(points, PICK[part], HOUR, now, toY, column);
    return { part, line, mouth: line.mouth };
  });
  const slider = useSlide(points, Math.max(0, now - column) / HOUR);
  const [cpu, gpu] = lines.map(({ mouth }) => mouth);
  // Muito perto uma da outra, só a da placa come as duas linhas.
  const together = cpu && gpu && Math.hypot(cpu[0] - gpu[0], cpu[1] - gpu[1]) < 20;
  const started = Boolean(cpu ?? gpu);
  const edge = gpu?.[0] ?? column;
  const ends = lines
    .flatMap(({ part, line }) => (line.last ? [{ part, y: line.last[1] }] : []))
    .sort((a, b) => a.y - b.y);
  // Com temperaturas parecidas, afasta os dois nomes por igual.
  const push = ends.length === 2 ? Math.max(0, LABEL_GAP - (ends[1].y - ends[0].y)) / 2 : 0;

  return (
    <section
      className={`hour ${gpuState}`}
      ref={ref}
      aria-label="Temperatura do processador e da placa de vídeo na última hora"
    >
      <svg
        ref={slider}
        key={started ? "on" : "off"}
        width={width}
        height={height}
        style={
          { "--area": `url(#${id}-area)`, "--corte": `url(#${id}-corte)` } as CSSProperties
        }
        aria-hidden="true"
      >
        <defs>
          <linearGradient id={`${id}-area`} className="fade" x1="0" y1="0" x2="0" y2="1">
            <stop className="top" />
            <stop className="bottom" offset="1" />
          </linearGradient>
          <linearGradient
            id={`${id}-lado`}
            gradientUnits="userSpaceOnUse"
            x1={edge + 1}
            x2={edge + 185}
            y1="0"
            y2="0"
          >
            <stop stopColor="#fff" stopOpacity="0" />
            <stop stopColor="#fff" offset="1" />
          </linearGradient>
          <mask id={`${id}-corte`} maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
            <rect width={width} height={height} fill={`url(#${id}-lado)`} />
          </mask>
        </defs>
        {ends.length > 0 && (
          <path className="guide" d={`M${now} ${Math.min(height * 0.2, ends[0].y)}V${base}`} />
        )}
        {!started && height > 0 && (
          <>
            <path className="flat" d={`M${column + 9} ${height * 0.48}H${width}`} />
            <Cunha size={SIZE.gpu} mouth="closed" at={[column, height * 0.48]} />
          </>
        )}
        <Eaten from={column} until={width - now}>
          {lines.map(({ part, line }) => (
            <g key={part} className={part}>
              <Curve line={line} floor={height} />
            </g>
          ))}
        </Eaten>
        {lines.map(
          ({ part, line, mouth }) =>
            mouth &&
            !(together && part === "cpu") && (
              <g key={part} className={mouth[0] > column ? `${part} slides` : part}>
                <Cunha
                  size={SIZE[part]}
                  mouth={line.last ? "live" : "closed"}
                  use={USE[part](points.at(-1)!)}
                  at={mouth}
                />
              </g>
            ),
        )}
      </svg>
      {ends.map(({ part, y }, index) => (
        <span
          key={part}
          className={`name-of ${part}`}
          style={{ left: now + 24, top: y + (index ? push : -push) }}
        >
          {NAMES[part]}
        </span>
      ))}
      <span className="time" style={{ left: "var(--inside)" }}>
        Há 1 hora
      </span>
      <span className="time centre" style={{ left: (column + now) / 2 }}>
        Há 30 min
      </span>
      <strong className="time centre" style={{ left: `${NOW * 100}%` }}>
        Agora
      </strong>
    </section>
  );
}
