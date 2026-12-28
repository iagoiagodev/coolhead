import { Fragment, type ReactNode } from "react";
import { useSize, useSlide, type Sensors } from "./hooks";
import {
  format,
  needsService,
  partStatus,
  readings,
  trace,
  visible,
  type Point,
  type Reading,
  type Unit,
} from "./logic";
import { Cunha, Curve, Digits, Eaten } from "./parts";
import { TurnOn } from "./TurnOn";

const MINUTES = 5;
/** Centro da Cunha, que come a linha pela esquerda. */
const MOUTH = 8;
type Key = keyof Omit<Point, "t">;
const CHARTS: [name: string, key: Key, unit: Unit, use: Key][] = [
  ["Temperatura da placa de vídeo", "gpuTemp", "temp", "gpuUse"],
  ["Temperatura do processador", "cpuTemp", "temp", "cpuUse"],
  ["Uso da placa de vídeo", "gpuUse", "pct", "gpuUse"],
];

export function Advanced({ sensors, fahrenheit }: { sensors: Sensors; fahrenheit: boolean }) {
  const { data, points, ranges, failed } = sensors;
  const last = failed ? undefined : points.at(-1);
  const missing = (key: keyof Point) => {
    if (!last || last[key] != null) return null;
    const status = partStatus(key === "cpuTemp" ? "cpu" : "gpu", data, points, failed);
    if (status.canTurnOn) return <TurnOn note={status.note} />;
    return <p>{status.note ?? status.word}</p>;
  };
  return (
    <div className="advanced">
      <section className="charts">
        {CHARTS.map(([name, key, unit, use]) => (
          <Chart
            key={key}
            name={name}
            value={format(last?.[key], unit, fahrenheit)}
            points={points}
            pick={(point) => point[key]}
            use={last?.[use]}
            missing={missing(key)}
          />
        ))}
      </section>
      <section className="sensors">
        {!data || failed ? (
          <p>{failed ? "Os sensores pararam de responder. Tentando de novo." : "Lendo os sensores..."}</p>
        ) : (
          <>
            {needsService(data, points) && !partStatus("cpu", data, points, failed).canTurnOn && (
              <TurnOn note="O FPS e a saúde dos discos precisam da permissão do Windows." />
            )}
            <table>
              <thead>
                <tr>
                  <th scope="col">Sensor</th>
                  <th scope="col">Agora</th>
                  <th scope="col">Mín.</th>
                  <th scope="col">Máx.</th>
                </tr>
              </thead>
              <tbody>
                {visible(readings(data), ranges).map((group) => (
                  <Fragment key={group.rows[0].id}>
                    <tr>
                      <th scope="rowgroup" colSpan={4}>
                        {group.title}
                      </th>
                    </tr>
                    {group.rows.map((row) => {
                      const range = ranges[row.id];
                      return (
                        <tr key={row.id}>
                          <td>{row.label}</td>
                          {row.text == null && <td>{format(row.value, row.unit, fahrenheit)}</td>}
                          {row.text != null ? (
                            <td colSpan={3}>{row.text}</td>
                          ) : range ? (
                            <>
                              <td>{format(range.min, row.unit, fahrenheit, true)}</td>
                              <td>{format(range.max, row.unit, fahrenheit, true)}</td>
                            </>
                          ) : (
                            <td colSpan={2}>{row.reason ?? "sem leitura"}</td>
                          )}
                        </tr>
                      );
                    })}
                  </Fragment>
                ))}
              </tbody>
            </table>
          </>
        )}
      </section>
    </div>
  );
}

function Chart(props: {
  name: string;
  value: string;
  points: Point[];
  pick: (point: Point) => Reading;
  use: Reading | undefined;
  missing: ReactNode;
}) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const toY = (value: number) => height - 2 - (Math.min(100, value) / 100) * (height - 4);
  const line = trace(props.points, props.pick, MINUTES * 60_000, width, toY, MOUTH);
  const { mouth } = line;
  const slider = useSlide(props.points, Math.max(0, width - MOUTH) / (MINUTES * 60_000));
  return (
    <figure>
      <figcaption>
        <h2>{props.name}</h2>
        <span>últimos {MINUTES} min</span>
        <strong>
          <Digits text={props.value} />
        </strong>
      </figcaption>
      <div ref={ref}>
        <svg ref={slider} key={mouth ? "on" : "off"} width={width} height={height} aria-hidden="true">
          <Eaten from={MOUTH}>
            <Curve line={line} floor={height} />
          </Eaten>
          {mouth ? (
            <g className={mouth[0] > MOUTH ? "slides" : undefined}>
              <Cunha size={16} mouth={line.last ? "live" : "closed"} use={props.use} at={mouth} />
            </g>
          ) : (
            props.missing &&
            height > 0 && (
              <>
                <path className="flat" d={`M${MOUTH + 9} ${height - 9}H${width}`} />
                <Cunha size={16} mouth="closed" at={[MOUTH, height - 9]} />
              </>
            )
          )}
        </svg>
        {props.missing}
      </div>
    </figure>
  );
}
