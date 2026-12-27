import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { HOUR, readings, toPoint, widen, type Point, type Ranges } from "./logic";
import type { Snapshot, SystemInfo } from "./types";

export interface Sensors {
  data: Snapshot | null;
  /** Última hora, só na memória: começa vazia quando o app abre. */
  points: Point[];
  ranges: Ranges;
  failed: boolean;
}

const add = (sensors: Sensors, data: Snapshot): Sensors => {
  const point = toPoint(data);
  return {
    data,
    points: [...sensors.points.filter((old) => point.t - old.t <= HOUR), point],
    ranges: widen(sensors.ranges, readings(data)),
    failed: false,
  };
};

export function useSensors(): Sensors {
  const [sensors, setSensors] = useState<Sensors>({
    data: null,
    points: [],
    ranges: {},
    failed: false,
  });

  useEffect(() => {
    if (import.meta.env.DEV && !isTauri()) {
      const state = new URLSearchParams(location.search).get("estado") ?? "ok";
      if (state === "carregando") return;
      void import("./demo").then(({ demoHour }) => {
        const hour = demoHour(state);
        setSensors({
          data: hour.at(-1)!,
          points: hour.map(toPoint),
          ranges: hour.map(readings).reduce(widen, {}),
          failed: false,
        });
      });
      return;
    }
    const listeners = [
      listen<Snapshot>("snapshot", ({ payload }) => setSensors((old) => add(old, payload))),
      listen("sensor-error", () => setSensors((old) => ({ ...old, failed: true }))),
    ];
    return () => listeners.forEach((listener) => void listener.then((stop) => stop()));
  }, []);

  return sensors;
}

export function useSystemInfo() {
  const [info, setInfo] = useState<SystemInfo | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    invoke<SystemInfo>("system_info").then(setInfo, () => setFailed(true));
  }, []);
  return { info, failed };
}

/** Tamanho real do elemento, para o gráfico não esticar o traço. */
export function useSize<T extends Element>() {
  const ref = useRef<T>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  useLayoutEffect(() => {
    const observer = new ResizeObserver(([{ contentRect }]) =>
      setSize({ width: contentRect.width, height: contentRect.height }),
    );
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  return [ref, size] as const;
}

export const THEMES = [
  { id: "grafite", name: "Grafite e coral", note: "Padrão" },
  { id: "noite", name: "Preto e roxo" },
  { id: "roxo", name: "Roxo" },
  { id: "mono", name: "Preto e branco" },
] as const;
export type Theme = (typeof THEMES)[number]["id"];
export type Mode = "automatico" | "claro" | "escuro";
export type Level = "simples" | "avancado";

export interface Settings {
  theme: Theme;
  mode: Mode;
  level: Level;
  fahrenheit: boolean;
}

const KEY = "coolhead";
const DEFAULTS: Settings = {
  theme: "grafite",
  mode: "automatico",
  level: "simples",
  fahrenheit: false,
};

function load(): Settings {
  try {
    const saved: Settings = { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
    return THEMES.some((theme) => theme.id === saved.theme) ? saved : DEFAULTS;
  } catch {
    return DEFAULTS;
  }
}

const systemDark = matchMedia("(prefers-color-scheme: dark)");

export function useSettings() {
  const [settings, setSettings] = useState(load);
  const [dark, setDark] = useState(systemDark.matches);

  useEffect(() => {
    const follow = () => setDark(systemDark.matches);
    systemDark.addEventListener("change", follow);
    return () => systemDark.removeEventListener("change", follow);
  }, []);

  const shade: "claro" | "escuro" =
    settings.mode === "automatico" ? (dark ? "escuro" : "claro") : settings.mode;

  useLayoutEffect(() => {
    document.documentElement.dataset.tema = settings.theme;
    document.documentElement.dataset.modo = shade;
    localStorage.setItem(KEY, JSON.stringify(settings));
  }, [settings, shade]);

  const change = (part: Partial<Settings>) => setSettings((old) => ({ ...old, ...part }));
  return { settings, shade, change };
}
