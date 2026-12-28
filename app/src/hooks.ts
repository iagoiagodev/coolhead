import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  answering,
  countToday,
  HOUR,
  readings,
  toPoint,
  widen,
  type Point,
  type Ranges,
  type Today,
} from "./logic";
import type { Snapshot, SystemInfo } from "./types";

export interface Sensors {
  data: Snapshot | null;
  /** Última hora, só na memória: começa vazia quando o app abre. */
  points: Point[];
  ranges: Ranges;
  failed: boolean;
  /** Leituras feitas hoje, somadas entre uma abertura e outra do app. */
  today: Today | null;
}

const TODAY_KEY = "coolhead-hoje";
function loadToday(): Today | null {
  try {
    const saved: Today | null = JSON.parse(localStorage.getItem(TODAY_KEY) ?? "null");
    return Number.isFinite(saved?.readings) ? saved : null;
  } catch {
    return null;
  }
}

const add = (sensors: Sensors, data: Snapshot): Sensors => {
  const point = toPoint(data);
  const groups = readings(data);
  return {
    data,
    points: [...sensors.points.filter((old) => point.t - old.t <= HOUR), point],
    ranges: widen(sensors.ranges, groups),
    failed: false,
    today: countToday(sensors.today, answering(groups), new Date(data.timestamp_ms)),
  };
};

export function useSensors(): Sensors {
  const [sensors, setSensors] = useState<Sensors>(() => ({
    data: null,
    points: [],
    ranges: {},
    failed: false,
    today: loadToday(),
  }));
  useEffect(() => {
    if (isTauri()) localStorage.setItem(TODAY_KEY, JSON.stringify(sensors.today));
  }, [sensors.today]);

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
          today: countToday(null, 412_880, new Date()),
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
    if (import.meta.env.DEV && !isTauri()) {
      void import("./demo").then(({ EXAMPLE_INFO }) => setInfo(EXAMPLE_INFO));
      return;
    }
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
  animations: boolean;
}

const KEY = "coolhead";
const DEFAULTS: Settings = {
  theme: "grafite",
  mode: "automatico",
  level: "simples",
  fahrenheit: false,
  animations: true,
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
const systemStill = matchMedia("(prefers-reduced-motion: reduce)");

function useMedia(media: MediaQueryList) {
  const [matches, setMatches] = useState(media.matches);
  useEffect(() => {
    const follow = () => setMatches(media.matches);
    media.addEventListener("change", follow);
    return () => media.removeEventListener("change", follow);
  }, [media]);
  return matches;
}

export function useSettings() {
  const [settings, setSettings] = useState(load);
  const dark = useMedia(systemDark);
  const still = useMedia(systemStill) || !settings.animations;

  const shade: "claro" | "escuro" =
    settings.mode === "automatico" ? (dark ? "escuro" : "claro") : settings.mode;

  useLayoutEffect(() => {
    document.documentElement.dataset.tema = settings.theme;
    document.documentElement.dataset.modo = shade;
    document.documentElement.dataset.movimento = still ? "nao" : "sim";
    localStorage.setItem(KEY, JSON.stringify(settings));
  }, [settings, shade, still]);

  const change = (part: Partial<Settings>) => setSettings((old) => ({ ...old, ...part }));
  return { settings, shade, change };
}
