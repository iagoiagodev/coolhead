import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  answering,
  countToday,
  HOUR,
  mainGpu,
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

/** O gráfico de 1 hora precisa de um pouco mais, para a linha ter o que mostrar enquanto desliza. */
const KEPT = HOUR + 120_000;
/** Trocou a placa principal: o que já foi lido é da outra. */
const forgetGpu = (sensors: Sensors): Sensors => ({
  ...sensors,
  points: sensors.points.map((point) => ({ ...point, gpuTemp: null, gpuUse: null })),
  ranges: Object.fromEntries(
    Object.entries(sensors.ranges).filter(([id]) => !id.startsWith("gpu")),
  ),
});
const add = (old: Sensors, data: Snapshot): Sensors => {
  const sensors = old.data && mainGpu(old.data)?.id !== mainGpu(data)?.id ? forgetGpu(old) : old;
  const point = toPoint(data);
  const groups = readings(data);
  return {
    data,
    points: [...sensors.points.filter((old) => point.t - old.t <= KEPT), point],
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
      const query = new URLSearchParams(location.search);
      const state = query.get("estado") ?? "ok";
      if (state === "carregando") return;
      let timer: number | undefined;
      let closed = false;
      void import("./demo").then(({ demoHour }) => {
        // `&vivo=1`: continua chegando uma leitura por segundo.
        if (query.has("vivo") && !closed) {
          timer = setInterval(() => setSensors((old) => add(old, demoHour(state).at(-1)!)), 1000);
        }
        const hour = demoHour(state);
        setSensors({
          data: hour.at(-1)!,
          points: hour.map(toPoint),
          ranges: hour.map(readings).reduce(widen, {}),
          failed: false,
          today: countToday(null, 412_880, new Date()),
        });
      });
      return () => {
        closed = true;
        clearInterval(timer);
      };
    }
    // Na bandeja a tela não se redesenha a cada leitura. Elas entram juntas quando a janela volta,
    // ou de minuto em minuto, para não acumular.
    let waiting: ((old: Sensors) => Sensors)[] = [];
    const enter = () => {
      const changes = waiting;
      waiting = [];
      setSensors((old) => changes.reduce((now, change) => change(now), old));
    };
    const receive = (change: (old: Sensors) => Sensors) => {
      waiting.push(change);
      if (!document.hidden || waiting.length >= 60) enter();
    };
    const back = () => {
      if (!document.hidden && waiting.length) enter();
    };
    document.addEventListener("visibilitychange", back);
    const listeners = [
      listen<Snapshot>("snapshot", ({ payload }) => receive((old) => add(old, payload))),
      listen("sensor-error", () => receive((old) => ({ ...old, failed: true }))),
    ];
    return () => {
      document.removeEventListener("visibilitychange", back);
      listeners.forEach((listener) => void listener.then((stop) => stop()));
    };
  }, []);

  return sensors;
}

export function useSystemInfo() {
  const [info, setInfo] = useState<SystemInfo | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (import.meta.env.DEV && !isTauri()) {
      void import("./demo").then(({ demoInfo }) =>
        setInfo(demoInfo(new URLSearchParams(location.search).get("estado"))),
      );
      return;
    }
    invoke<SystemInfo>("system_info").then(setInfo, () => setFailed(true));
  }, []);
  return { info, failed };
}

/** A placa que a pessoa pôs na frente. `null` na escolha automática. */
export function useMainGpu() {
  const [id, setId] = useState<string | null>(null);
  const [problem, setProblem] = useState(false);
  useEffect(() => {
    if (isTauri()) void invoke<string | null>("main_gpu").then(setId);
  }, []);
  const choose = (next: string | null) => {
    if (!isTauri()) return setId(next);
    invoke("set_main_gpu", { id: next }).then(
      () => {
        setId(next);
        setProblem(false);
      },
      () => setProblem(true),
    );
  };
  return { id, problem, choose };
}

/** Uma chave que o programa guarda, com os comandos `nome` e `set_nome`. `on` é `null` até ser lida. */
export function useSavedSwitch(name: "autostart" | "game_alert", usual: boolean) {
  const [on, setOn] = useState<boolean | null>(isTauri() ? null : usual);
  const [problem, setProblem] = useState(false);
  useEffect(() => {
    if (isTauri()) invoke<boolean>(name).then(setOn, () => setProblem(true));
  }, [name]);
  const choose = (next: boolean) => {
    if (!isTauri()) return setOn(next);
    invoke(`set_${name}`, { on: next }).then(
      () => {
        setOn(next);
        setProblem(false);
      },
      () => setProblem(true),
    );
  };
  return { on, problem, choose };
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

/** Um pouco mais que o tempo entre duas leituras, para uma leitura atrasada não parar a linha. */
const SLIDE_MS = 1200;
/**
 * Faz tudo que é `.slides` andar sem parar. A cada leitura o desenho já está no lugar novo, então
 * ele parte de onde estava na tela e chega lá aos poucos. `speed` é em px por ms.
 */
export function useSlide(points: Point[], speed: number) {
  const ref = useRef<SVGSVGElement>(null);
  const slide = useRef({ reading: 0, from: 0, started: 0 });
  const reading = points.at(-1)?.t ?? 0;
  useLayoutEffect(() => {
    const old = slide.current;
    const passed = reading - old.reading;
    if (!passed) return;
    const now = performance.now();
    const left = old.from * Math.max(0, 1 - (now - old.started) / SLIDE_MS);
    const still = document.documentElement.dataset.movimento !== "sim";
    // Depois de uma falha, ou na primeira leitura, a linha só aparece no lugar.
    const from = still || passed < 0 || passed > 3000 ? 0 : left + passed * speed;
    slide.current = { reading, from, started: now };
    if (!from) return;
    for (const element of ref.current?.querySelectorAll(".slides") ?? []) {
      // Em passos menores que 1 px, que o olho não vê: desenhar em todo quadro gastaria processador.
      element.animate(
        { transform: [`translateX(${from}px)`, "translateX(0)"] },
        { duration: SLIDE_MS, easing: "steps(15)" },
      );
    }
  }, [reading, speed]);
  return ref;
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
