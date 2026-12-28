import { Fragment, type ReactNode } from "react";
import { useSize, type Sensors } from "./hooks";
import {
  format,
  partStatus,
  readings,
  trace,
  type Point,
  type Reading,
  type Unit,
} from "./logic";
import { Cunha, Curve, Digits } from "./parts";
import { TurnOn } from "./TurnOn";

const MINUTES = 5;
/** Espaço no fim da linha para a Cunha. */
const TIP = 13;
const CHARTS: [string, keyof Omit<Point, "t">, Unit][] = [
  ["Temperatura da placa de vídeo", "gpuTemp", "temp"],
  ["Temperatura do processador", "cpuTemp", "temp"],
  ["Uso da placa de vídeo", "gpuUse", "pct"],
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
        {CHARTS.map(([name, key, unit]) => (
          <Chart
            key={key}
            name={name}
            value={format(last?.[key], unit, fahrenheit)}
            points={points}
            pick={(point) => point[key]}
            missing={missing(key)}
          />
        ))}
      </section>
      <section className="sensors">
        {!data || failed ? (
          <p>{failed ? "Os sensores pararam de responder. Tentando de novo." : "Lendo os sensores..."}</p>
        ) : (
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
              {readings(data).map((group) => (
                <Fragment key={group.title}>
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
                        <td>{format(row.value, row.unit, fahrenheit)}</td>
                        {range ? (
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
  missing: ReactNode;
}) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const toY = (value: number) => height - 2 - (Math.min(100, value) / 100) * (height - 4);
  const line = trace(props.points, props.pick, MINUTES * 60_000, Math.max(0, width - TIP), toY);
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
        <svg width={width} height={height} aria-hidden="true">
          <Curve line={line} floor={height} />
          {line.last && <Cunha size={16} at={[line.last[0] + 4, line.last[1]]} />}
        </svg>
        {props.missing}
      </div>
    </figure>
  );
}
