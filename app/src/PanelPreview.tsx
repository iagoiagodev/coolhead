// Prévia do overlay. As medidas são as mesmas de crates/pcmon-ingame/src/layout.rs.
import { useState, type CSSProperties } from "react";
import { useSize } from "./hooks";
import type { PanelConfig, PanelStyle, PanelView } from "./panel";

// Céu, montanhas ao longe, montanhas, chão e estrada.
const SCENES = {
  dia: { name: "Dia", colors: ["#9DB2BA", "#71828A", "#525F57", "#434D46", "#B3AA92"] },
  neve: { name: "Clara", colors: ["#F2F6F8", "#DCE5EA", "#FFFFFF", "#EDF2F5", "#C9D5DC"] },
  noite: { name: "Escura", colors: ["#0B0F16", "#141B25", "#0E131B", "#07090D", "#1D2632"] },
};
const SHAPES = [
  "M0 380 170 230 300 330 470 170 660 350 810 260 1000 360 1130 260 1280 350V720H0Z",
  "M0 460 220 360 430 440 640 380 900 460 1120 380 1280 430V720H0Z",
  "M0 560C240 500 420 540 640 520S1080 500 1280 550V720H0Z",
  "M628 522h26L790 720H520Z",
];
type Scene = keyof typeof SCENES;

/** Tamanho na prévia: ela é bem menor que a tela do jogo. */
const ZOOM: Record<PanelStyle, number> = { line: 0.86, compact: 1, text: 1, full: 0.8, bar: 0.47 };
const MARGIN = 16;
/** Altura guardada para a escolha da cena, quando ela não cabe ao lado do overlay. */
const SCENES_HEIGHT = 62;
/** O que a escolha da cena ocupa além das palavras, com a folga até o overlay. */
const SCENES_EDGES = 28;

export function PanelPreview({ view, config }: { view: PanelView; config: PanelConfig }) {
  const [scene, setScene] = useState<Scene>("dia");
  const [stage, room] = useSize<HTMLDivElement>();
  const [box, size] = useSize<HTMLDivElement>();
  const [scenes, scenesSize] = useSize<HTMLFieldSetElement>();
  const [vertical, horizontal] = config.position.split("_");
  const fit = (height: number) =>
    Math.min(
      (ZOOM[view.style] * config.scale_pct) / 100,
      (room.width - 2 * MARGIN) / (size.width || 1),
      height / (size.height || 1),
    );
  const whole = fit(room.height - 2 * MARGIN);
  const left = room.width - size.width * whole;
  const beside = horizontal === "center" ? left / 2 : left - MARGIN;
  const scale =
    beside >= scenesSize.width + SCENES_EDGES ? whole : fit(room.height - MARGIN - SCENES_HEIGHT);
  const place: CSSProperties = {
    left: { left: MARGIN, center: "50%" }[horizontal],
    right: horizontal === "right" ? MARGIN : undefined,
    top: vertical === "top" ? MARGIN : undefined,
    bottom: vertical === "bottom" ? MARGIN : undefined,
    transformOrigin: `${vertical} ${horizontal === "center" ? "left" : horizontal}`,
    transform: `scale(${Math.max(0, scale)})${horizontal === "center" ? " translateX(-50%)" : ""}`,
  };
  const { colors } = SCENES[scene];
  return (
    <div className="scene" ref={stage}>
      <svg viewBox="0 0 1280 720" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        <path fill={colors[0]} d="M0 0H1280V720H0Z" />
        {SHAPES.map((shape, index) => (
          <path key={shape} fill={colors[index + 1]} d={shape} />
        ))}
      </svg>
      <div className="overlay-place" ref={box} style={place} role="img" aria-label="Prévia do overlay">
        <Overlay view={view} config={config} />
      </div>
      <fieldset
        className={`scenes ${vertical === "top" ? "at-bottom" : "at-top"} ${horizontal === "right" ? "at-left" : "at-right"}`}
        ref={scenes}
        aria-label="Testar em outra cena"
      >
        {Object.entries(SCENES).map(([id, { name }]) => (
          <label key={id}>
            <input
              type="radio"
              name="cena"
              checked={id === scene}
              onChange={() => setScene(id as Scene)}
            />
            {name}
          </label>
        ))}
      </fieldset>
    </div>
  );
}

type PartView = PanelView["parts"][number];

function Reading({ part, name }: { part: PartView; name: "temperature" | "usage" | "clock" | "power" }) {
  const text = part[name];
  if (text == null) return null;
  const hot = name === "temperature" && part.hot;
  return (
    <span className={`sensor is-${name}${hot ? " hot" : ""}`}>
      {hot && (
        <svg width="13" height="12" viewBox="0 0 13 12" aria-hidden="true">
          <path d="M6.5 .5 12.8 11.5H.2Z" />
        </svg>
      )}
      {text}
    </span>
  );
}

const READINGS = ["temperature", "usage", "clock", "power"] as const;

/** Como nos jogos (crates/pcmon-ingame/src/draw.rs): o topo é no mínimo o dobro da média. */
function chartLine(times: number[]): string {
  const average = times.reduce((sum, ms) => sum + ms, 0) / times.length;
  const highest = Math.max(average * 2, ...times);
  const first = CHART_POINTS - times.length;
  return times
    .map((ms, index) => `${((first + index) * 100) / (CHART_POINTS - 1)},${100 - (ms * 100) / highest}`)
    .join(" ");
}
const CHART_POINTS = 120;

/** A marca do overlay, nas medidas de crates/pcmon-ingame/src/draw.rs. */
const MiniCunha = ({ size }: { size: number }) => (
  <svg className="mini-cunha" width={size} height={size} viewBox="0 0 20 20" aria-hidden="true">
    <path d="M10.6 10L16.9 15A8.8 8.8 0 1 1 16.9 5Z" />
  </svg>
);

export function Overlay(props: { view: PanelView; config: PanelConfig; chart?: number[] }) {
  const { view, config, chart: times = [] } = props;
  const compact = view.style === "compact";
  const card = view.style === "compact" || view.style === "full" || view.style === "text";
  const others = view.parts.some((part) => part.usage ?? part.clock ?? part.power);
  const used = READINGS.filter((name) => view.parts.some((part) => part[name] != null));
  const chart = view.frame_time != null && (
    <i className="chart">
      {times.length > 1 && (
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
          {view.outline && <polyline className="dark" points={chartLine(times)} />}
          <polyline points={chartLine(times)} />
        </svg>
      )}
    </i>
  );
  const averages = view.averages.length > 0 && (
    <div className="averages">
      {view.averages.map(({ label, value }) => (
        <div key={label}>
          <span>{label}</span>
          <b>{value}</b>
        </div>
      ))}
    </div>
  );
  const empty =
    view.fps == null && view.frame_time == null && !averages && !view.parts.length && !view.memories.length;
  if (empty) return null;
  const background = view.style === "text" ? 0 : config.opacity_pct;
  return (
    <div
      className={`overlay ${view.style === "line" ? "one-line" : view.style}${view.outline ? " outline" : ""}${view.fahrenheit ? " fahrenheit" : ""}`}
      style={
        {
          "--cor": config.accent,
          background: `rgb(16 19 22 / ${background}%)`,
          boxShadow: background ? undefined : "none",
        } as CSSProperties
      }
    >
      {(view.fps ?? (card ? view.frame_time : null)) != null && (
        <div className="top-row">
          {view.fps != null && (
            <span className="fps">
              <b>{view.fps}</b> {view.mark ? <MiniCunha size={view.style === "line" ? 15 : 22} /> : "FPS"}
            </span>
          )}
          {card && view.frame_time != null && (
            <div className="frame-corner">
              <span className="frame">{view.frame_time}</span>
              {compact && chart}
            </div>
          )}
        </div>
      )}
      {view.style === "line" && view.frame_time != null && (
        <span className="frame">{view.frame_time}</span>
      )}
      {!compact && chart}
      {averages}
      {view.parts.length > 0 && (
        <div className={`parts${compact && !others ? " side" : ""}`}>
          {view.parts.map((part) => (
            <div key={part.label}>
              <span>{part.label}</span>
              <div>
                {used.map((name) =>
                  part[name] == null ? (
                    <span key={name} className={`sensor is-${name}`} />
                  ) : (
                    <Reading key={name} part={part} name={name} />
                  ),
                )}
              </div>
            </div>
          ))}
        </div>
      )}
      {view.memories.length > 0 && (
        <div className="memories">
          {view.memories.map(({ label, value, used }) => (
            <div key={label}>
              <span>{label}</span>
              {view.style === "full" && used != null && (
                <i>
                  <i style={{ width: `${used * 100}%` }} />
                </i>
              )}
              <b>{value}</b>
            </div>
          ))}
        </div>
      )}
      {view.note && (
        <span className={view.note.quiet ? "notice-line quiet" : "notice-line"}>
          {view.note.recording && <MiniCunha size={11} />}
          {view.note.text}
        </span>
      )}
    </div>
  );
}
