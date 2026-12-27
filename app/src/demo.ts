// Dados de EXEMPLO, só para os testes e para ver a tela no navegador com `npm run dev`
// (`?estado=ok|atencao|quente|semleitura|semplaca|carregando`). O app de verdade nunca usa isto.
import type {
  Metric,
  OpenWindow,
  PanelConfig,
  PanelGame,
  PanelInfo,
  PanelView,
  Situation,
} from "./panel";
import type { Snapshot } from "./types";

const GB = 1024 ** 3;

interface Options {
  t?: number;
  cpuTemp?: number | null;
  gpuTemp?: number | null;
  gpuUse?: number | null;
  cpuUse?: number;
}

export function example(options: Options): Snapshot {
  const { t = 0, cpuTemp = 63, gpuTemp = 54, gpuUse = 31, cpuUse = 22 } = options;
  const missing = gpuTemp == null;
  return {
    timestamp_ms: t,
    cpu: {
      usage_pct: cpuUse,
      clock_mhz: 4100,
      threads: [],
      temperature_c: cpuTemp,
      temperature_max_c: 90,
      power_w: cpuTemp == null ? null : 45,
      driver: cpuTemp == null ? "needs_service" : "ready",
    },
    memory: { total_bytes: 16 * GB, used_bytes: 6.1 * GB, available_bytes: 9.9 * GB },
    gpus: [
      {
        name: "Placa de exemplo",
        usage_pct: missing ? null : gpuUse,
        temperature_c: gpuTemp,
        temperature_max_c: 87,
        core_clock_mhz: missing ? null : 1900,
        memory_clock_mhz: missing ? null : 8000,
        vram_used_bytes: missing ? null : 5.6 * GB,
        vram_total_bytes: missing ? null : 8 * GB,
        fan_pct: missing ? null : 30,
        power_w: missing ? null : 60,
        power_limit_w: missing ? null : 115,
      },
    ],
    disks: [{ name: "0 C:", active_pct: 4, read_bytes_per_s: 2e6, write_bytes_per_s: 5e5 }],
    networks: [{ name: "Rede", received_bytes_per_s: 1e6, sent_bytes_per_s: 1e5 }],
    fps_state: "needs_permission",
    fps: null,
  };
}

export function demoHour(state: string): Snapshot[] {
  const target =
    { atencao: [76, 88], quente: [90, 97], semplaca: [null, null] }[state] ?? [54, 31];
  const now = Date.now();
  return Array.from({ length: 3600 }, (_, i) => {
    const rise = 1 / (1 + Math.exp((3000 - i) / 120));
    const mix = (from: number, to: number | null) =>
      to == null ? null : from + (to - from) * rise + 3 * Math.sin(i / 90);
    return example({
      t: now - (3599 - i) * 1000,
      cpuTemp: state === "semleitura" ? null : 61 + 4 * Math.sin(i / 200),
      gpuTemp: mix(50, target[0]),
      gpuUse: mix(25, target[1]),
      cpuUse: 22 + 12 * Math.sin(i / 40),
    });
  });
}

/** `?overlay=` com uma situação de `panel.ts`. */
export function demoPanel(situation: Situation, fahrenheit = false): PanelInfo {
  const base: Metric[] = ["fps", "average", "low_1", "low_01", "cpu_temperature", "gpu_temperature"];
  const all: Metric[] = [
    ...base,
    ...(["frame_time", "vram", "memory"] as const),
    ...(["cpu", "gpu"] as const).flatMap((part) =>
      (["usage", "clock", "power"] as const).map((name): Metric => `${part}_${name}`),
    ),
  ];
  const config: PanelConfig = {
    style: "compact",
    position: "top_left",
    scale_pct: 100,
    opacity_pct: 86,
    accent: "#ff7f5c",
    items: { line: base, compact: base, text: base, full: all, bar: all },
    fahrenheit,
  };
  const quiet = ["off", "no_games", "waiting"].includes(situation);
  const key = (number: number) => ({ ctrl: true, alt: true, shift: false, key: number });
  return {
    on: situation !== "off",
    config,
    view: demoView(config),
    status: {
      situation,
      game: quiet ? null : "Jogo de exemplo",
      path: quiet ? null : "C:\\exemplo\\1.exe",
    },
    reset_seconds: null,
    hotkeys: [
      { action: "toggle_panel", hotkey: key(118), state: "active" },
      { action: "panel_style", hotkey: key(120), state: "active" },
      { action: "pick_window", hotkey: key(116), state: "active" },
      { action: "reset_stats", hotkey: key(117), state: "active" },
    ],
    window: null,
  };
}

export function demoView(config: PanelConfig): PanelView {
  const has = (metric: Metric) => config.items[config.style].includes(metric);
  const short = config.style === "bar" || config.style === "line";
  const part = (id: "cpu" | "gpu", values: string[], hot: boolean) => ({
    label: id.toUpperCase(),
    hot,
    temperature: has(`${id}_temperature`) ? values[0] : null,
    usage: has(`${id}_usage`) ? values[1] : null,
    clock: has(`${id}_clock`) ? values[2] : null,
    power: has(`${id}_power`) ? values[3] : null,
  });
  return {
    style: config.style,
    outline: config.style === "text",
    fahrenheit: config.fahrenheit,
    fps: has("fps") ? "—" : null,
    frame_time: has("frame_time") ? "—" : null,
    averages: (
      [
        ["average", "Média"],
        ["low_1", "1% low"],
        ["low_01", "0,1% low"],
      ] as const
    )
      .filter(([metric]) => has(metric))
      .map(([, label]) => ({ label, value: "—" })),
    parts: [
      part("cpu", [config.fahrenheit ? "145°F" : "63°", "48%", "4,6 GHz", "82 W"], false),
      part("gpu", [config.fahrenheit ? "188°F" : "87°", "94%", "2,7 GHz", "212 W"], has("gpu_temperature")),
    ].filter((item) => item.temperature ?? item.usage ?? item.clock ?? item.power),
    memories: [
      { on: has("vram"), label: "VRAM", used: 9.1, total: 12 },
      { on: has("memory"), label: "RAM", used: 22.7, total: 32 },
    ]
      .filter((memory) => memory.on)
      .map(({ label, used, total }) => ({
        label,
        value: `${String(used).replace(".", ",")}${short ? "" : ` / ${total}`} GB`,
        used: used / total,
      })),
  };
}

export const demoWindows: OpenWindow[] = [
  { id: 1, name: "Editor de exemplo", title: "Projeto de exemplo", game: false, protected: false, chosen: false },
  { id: 2, name: "Navegador de exemplo", title: "Página de exemplo", game: false, protected: false, chosen: false },
  { id: 3, name: "Jogo de exemplo", title: "Em janela", game: true, protected: false, chosen: false },
  { id: 4, name: "Exemplo protegido", title: "Exemplo protegido", game: true, protected: true, chosen: false },
];

export const demoGames: PanelGame[] = [
  { path: "C:\\exemplo\\1.exe", name: "Jogo de exemplo", on: true, protected: false, game: true },
  { path: "C:\\exemplo\\2.exe", name: "Segundo exemplo", on: false, protected: false, game: true },
  { path: "C:\\exemplo\\3.exe", name: "Exemplo protegido", on: false, protected: true, game: true },
  { path: "C:\\exemplo\\4.exe", name: "Programa de exemplo", on: false, protected: false, game: false },
];
