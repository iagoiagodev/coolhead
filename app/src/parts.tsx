// Peças pequenas usadas em mais de uma tela. Ícones e medidas vêm do design.
import { useEffect, useRef, type CSSProperties, type ReactNode, type Ref } from "react";
import type { Sensors, Theme } from "./hooks";
import { answering, readings, type Line, type State } from "./logic";

const PATHS = {
  inicio:
    "M4 10.5 12 4l8 6.5V18a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2ZM9.5 20v-5.5h5V20",
  testes:
    "M4.5 17a8.5 8.5 0 1 1 15 0M12 13l3.5-4.5M12 14.2a1.2 1.2 0 1 0 0-2.4 1.2 1.2 0 0 0 0 2.4Z",
  pc: "M5 5h14a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 16H5a1.5 1.5 0 0 1-1.5-1.5v-8A1.5 1.5 0 0 1 5 5ZM9 20h6M12 16v4",
  ajustes:
    "M4 8h9M17 8h3M4 16h3M11 16h9M15 10a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM9 18a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z",
  historico: "M12 7.5V12l3 2M4.5 12A7.5 7.5 0 1 0 7 6.4L4.5 8.5M4.5 4.8v3.7h3.7",
  cpu: "M8.5 6h7A2.5 2.5 0 0 1 18 8.5v7a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 6 15.5v-7A2.5 2.5 0 0 1 8.5 6ZM10 10h4v4h-4ZM9.5 3v3M14.5 3v3M9.5 18v3M14.5 18v3M3 9.5h3M3 14.5h3M18 9.5h3M18 14.5h3",
  gpu: "M3 4.5V20M3 7h16a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H3M7 17v2.5h6V17M14 14.8a2.8 2.8 0 1 0 0-5.6 2.8 2.8 0 0 0 0 5.6ZM6.5 10v4",
  ram: "M4 7h16a1 1 0 0 1 1 1v2.5a1.5 1.5 0 0 0 0 3V17H3v-3.5a1.5 1.5 0 0 0 0-3V8a1 1 0 0 1 1-1ZM8 10.5v3M12 10.5v3M16 10.5v3",
  disco:
    "M6 4.5h12A1.5 1.5 0 0 1 19.5 6v12a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V6A1.5 1.5 0 0 1 6 4.5ZM4.5 14.5h15M15.5 17h.5",
  ok: "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM8.3 12.3l2.5 2.5 5-5.5",
  atencao: "M12 4.5 21 19.5H3ZM12 10v4.5M12 16.8v.2",
  alertas: "M12 4.5 21 19.5H3ZM12 10v4.5M12 16.8v.2",
  quente:
    "M12 3.5c.5 3.5 5.5 5.5 5.5 10.5a5.5 5.5 0 0 1-11 0c0-2 1-3.3 2-4.3.3 1.5 1 2.3 2 2.8C10.3 9.5 10.5 6 12 3.5Z",
  aparencia:
    "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM12 3.5v17M12 8h6.5M12 12h8.5M12 16h6.5",
  teclado:
    "M5 6.5h14A2 2 0 0 1 21 8.5v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2ZM7 10h.1M10.3 10h.1M13.7 10h.1M17 10h.1M8 14h8",
  painel:
    "M5 5h14a1.5 1.5 0 0 1 1.5 1.5v11A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5v-11A1.5 1.5 0 0 1 5 5ZM7 8.5h5M7 11.5h3",
  trocar: "M4 8.5h15M19 8.5 15.5 5M19 8.5 15.5 12M20 15.5H5M5 15.5 8.5 12M5 15.5 8.5 19",
  reiniciar: "M19.5 12A7.5 7.5 0 1 1 17 6.4L19.5 8.5M19.5 4.8v3.7h-3.7",
  mais: "M12 5v14M5 12h14",
  app: "M5.5 4.5h13A1.5 1.5 0 0 1 20 6v12a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18V6a1.5 1.5 0 0 1 1.5-1.5ZM4 9h16",
  otimizar: "M13.5 3.5 5.5 13.5h6l-1 7 8-10h-6Z",
  desfazer: "M8.5 5 4.5 9l4 4M4.5 9H14a5.5 5.5 0 0 1 0 11h-4",
  marcar: "M6.5 20.5V4.5M6.5 5h11L15 9l2.5 4h-11",
  abaixo: "M6 9.5l6 6 6-6",
  voltar: "M14.5 5.5 8 12l6.5 6.5",
  jogos:
    "M8 7.5h8a5 5 0 0 1 4.9 4.1l.6 3.7a2.3 2.3 0 0 1-4.1 1.7L16 15.5H8L6.6 17a2.3 2.3 0 0 1-4.1-1.7l.6-3.7A5 5 0 0 1 8 7.5ZM8.5 10v3M7 11.5h3M15 11.5h.1M17 11.5h.1",
  gravar:
    "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
  foto:
    "M4.5 7.5h3l1.5-2.5h6l1.5 2.5h3A1.5 1.5 0 0 1 21 9v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18V9a1.5 1.5 0 0 1 1.5-1.5ZM12 16.5a3.3 3.3 0 1 0 0-6.6 3.3 3.3 0 0 0 0 6.6Z",
  escudo:
    "M12 3.5 19 6v5.5c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6ZM9 12l2.2 2.2L15 10",
  conectar: "M9 3.5v5M15 3.5v5M6.5 8.5h11V11a5.5 5.5 0 0 1-11 0ZM12 16.5v4",
  copiar:
    "M10 8.5h8.5A1.5 1.5 0 0 1 20 10v8.5a1.5 1.5 0 0 1-1.5 1.5H10a1.5 1.5 0 0 1-1.5-1.5V10A1.5 1.5 0 0 1 10 8.5ZM15.5 8.5v-3A1.5 1.5 0 0 0 14 4H5.5A1.5 1.5 0 0 0 4 5.5V14a1.5 1.5 0 0 0 1.5 1.5h3",
  rede: "M8 19V5M8 5 4.5 8.5M8 5l3.5 3.5M16 5v14M16 19l-3.5-3.5M16 19l3.5-3.5",
  limpar: "M4.5 7h15M9 7V4.5h6V7M6.5 7l.9 11.1a1.5 1.5 0 0 0 1.5 1.4h6.2a1.5 1.5 0 0 0 1.5-1.4L17.5 7M10.3 10.5V16M13.7 10.5V16",
  ligar: "M12 3.5V12M7.3 6.5a7.5 7.5 0 1 0 9.4 0",
  frio: "M12 3.5v17M4.64 7.75l14.72 8.5M19.36 7.75l-14.72 8.5M9.8 5.2 12 7.4l2.2-2.2M9.8 18.8l2.2-2.2 2.2 2.2",
  semleitura: "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM8.5 12h7",
};
export type IconName = keyof typeof PATHS;

export const STATE_ICONS: Record<State, IconName> = {
  frio: "frio",
  ok: "ok",
  atencao: "atencao",
  quente: "quente",
  semlimite: "semleitura",
  semleitura: "semleitura",
  carregando: "testes",
};

export function Icon({ name, size = 20 }: { name: IconName; size?: number }) {
  return (
    <svg className="icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}

const LOGOS = import.meta.glob<string>("./assets/coolhead-*.svg", {
  eager: true,
  query: "?url",
  import: "default",
});

/** O símbolo do topo, sem fundo. A boca mexe durante um teste e a ponta da linha pisca ao gravar. */
export function Mark({ state }: { state?: "testando" | "gravando" | "quente" }) {
  return (
    <svg className={`mark ${state ?? ""}`} width="23" height="18" viewBox="0 0 23 18" aria-hidden="true">
      <path d="M8.8 9L14.3 13.5A7.5 7.5 0 1 1 14.3 4.5Z" />
      {state === "gravando" ? (
        <>
          <path d="M13 9.8L15.3 7.4L17 9.2L18.3 7.4" />
          <circle cx="19.9" cy="5.2" r="2.7" />
        </>
      ) : (
        <path d="M13 9.8L15.3 7.4L17.3 9.5L21.5 4" />
      )}
    </svg>
  );
}

/**
 * A marca sozinha, na ponta esquerda dos gráficos. `mouth`: `live` abre e fecha enquanto chegam leituras,
 * `closed` é sem leitura, `open` fica parada.
 */
export function Cunha(props: {
  size: number;
  mouth?: "live" | "closed" | "open";
  /** Uso da peça, em %. Acima da metade a boca acelera, até o dobro. */
  use?: number | null;
  /** Centro, quando fica dentro de um gráfico. */
  at?: [x: number, y: number];
  style?: CSSProperties;
}) {
  const { size, mouth = "live", use, at, style } = props;
  const path = useRef<SVGPathElement>(null);
  const pace = 1 + Math.min(1, Math.max(0, ((use ?? 0) - 50) / 50));
  // Muda a velocidade sem recomeçar a mordida.
  useEffect(() => {
    for (const animation of path.current!.getAnimations()) {
      if ((animation as CSSAnimation).animationName === "boca") animation.updatePlaybackRate(pace);
    }
  });
  return (
    <svg
      className={`cunha ${mouth}`}
      width={size}
      height={size}
      x={at && at[0] - size / 2}
      y={at && at[1] - size / 2}
      viewBox="0 0 100 100"
      style={style}
      aria-hidden="true"
    >
      <path ref={path} d="M53 50L85.14 76.48A44 44 0 1 1 85.14 23.52Z" />
    </svg>
  );
}

/** Texto em que só o algarismo que mudou desliza. */
export function Digits({ text }: { text: string }) {
  return (
    <span className="digits">
      <span className="hidden">{text}</span>
      <span aria-hidden="true">
        {[...text].map((letter, index) => (
          <i key={`${index}${letter}`}>{letter}</i>
        ))}
      </span>
    </span>
  );
}

/** Sensores que respondem e leituras feitas hoje. Abre a lista de sensores. */
export function Counter({ sensors, open }: { sensors: Sensors; open: () => void }) {
  const { data, failed, today } = sensors;
  if (!data || failed || !today) return null;
  return (
    <button type="button" className="counter" title="Ver os sensores" onClick={open}>
      Lendo {answering(readings(data))} sensores, 1 vez por segundo.{" "}
      <b>{today.readings.toLocaleString("pt-BR")}</b> leituras hoje.
    </button>
  );
}

export function Logo({ theme, shade, size }: { theme: Theme; shade: string; size: number }) {
  return (
    <img
      src={LOGOS[`./assets/coolhead-${theme}-${shade}.svg`]}
      width={size}
      height={size}
      alt=""
      draggable={false}
    />
  );
}

export function Pills<T extends string>(props: {
  label: string;
  options: readonly (readonly [T, string])[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <fieldset className="pills" aria-label={props.label}>
      {props.options.map(([id, name]) => (
        <label key={id}>
          <input
            type="radio"
            name={props.label}
            checked={id === props.value}
            onChange={() => props.onChange(id)}
          />
          {name}
        </label>
      ))}
    </fieldset>
  );
}

export function Switch(props: {
  ref?: Ref<HTMLInputElement>;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <input
      ref={props.ref}
      type="checkbox"
      role="switch"
      checked={props.checked}
      disabled={props.disabled}
      onChange={(event) => props.onChange(event.target.checked)}
    />
  );
}

/** Área e linha de um gráfico já calculado, até a base `floor`. */
/** A linha que desliza, cortada no centro da Cunha e em Agora. `until` é a sobra da direita. */
export function Eaten(props: { from: number; until?: number; children: ReactNode }) {
  const { from, until = 0, children } = props;
  return (
    <g style={{ clipPath: `inset(0 ${until}px 0 ${from}px) view-box` }}>
      <g className="drawn">
        <g className="slides">{children}</g>
      </g>
    </g>
  );
}

export function Curve({ line, floor }: { line: Line; floor: number }) {
  return line.parts.map((part, index) => {
    const path = part.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join("L");
    return (
      <g key={index}>
        <path
          className="area"
          d={`M${path}L${part.at(-1)![0].toFixed(1)} ${floor}L${part[0][0].toFixed(1)} ${floor}Z`}
        />
        <path className="line" d={`M${path}`} />
      </g>
    );
  });
}
