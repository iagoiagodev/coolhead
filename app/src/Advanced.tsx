import { Fragment } from "react";
import { useSize, type Sensors } from "./hooks";
import { format, readings, trace, type Point, type Reading, type Unit } from "./logic";
import { Curve } from "./parts";

const MINUTES = 5;
const CHARTS: [string, keyof Omit<Point, "t">, Unit][] = [
  ["Temperatura da placa de vídeo", "gpuTemp", "temp"],
  ["Uso da placa de vídeo", "gpuUse", "pct"],
  ["Uso do processador", "cpuUse", "pct"],
];

export function Advanced({ sensors, fahrenheit }: { sensors: Sensors; fahrenheit: boolean }) {
  const { data, points, ranges, failed } = sensors;
  const last = failed ? undefined : points.at(-1);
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
          />
        ))}
      </section>
      <section className="sensors">
        {!data || failed ? (
          <p>{failed ? "Não consegui ler os sensores. Tentando de novo." : "Lendo os sensores..."}</p>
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
}) {
  const [ref, { width, height }] = useSize<HTMLDivElement>();
  const toY = (value: number) => height - 2 - (Math.min(100, value) / 100) * (height - 4);
  const line = trace(props.points, props.pick, MINUTES * 60_000, width, toY);
  return (
    <figure>
      <figcaption>
        <h2>{props.name}</h2>
        <span>últimos {MINUTES} min</span>
        <strong>{props.value}</strong>
      </figcaption>
      <div ref={ref}>
        <svg width={width} height={height} aria-hidden="true">
          <Curve line={line} floor={height} />
        </svg>
      </div>
    </figure>
  );
}
