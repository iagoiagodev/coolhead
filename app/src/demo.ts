// Dados de EXEMPLO, só para os testes e para ver a tela no navegador com `npm run dev`
// (`?estado=ok|atencao|quente|semleitura|semplaca|duasplacas|intel|carregando|comecando`). O app de verdade nunca usa isto.
import type { BeforeAfter, Change, Curve, Opened } from "./recording";
import type {
  Metric,
  OpenWindow,
  PanelConfig,
  PanelGame,
  PanelInfo,
  PanelView,
  Situation,
} from "./panel";
import type { Outcome, PcSetup, Range, Run, Score } from "./bench";
import type { AiApp, AiInfo } from "./ai";
import type { Now, Played, SessionsInfo } from "./played";
import type { GameOptionsInfo, MyGame, OpenProgram } from "./myGames";
import type { Snapshot, SystemInfo } from "./types";
import type { ComparisonInfo, Measure, Test } from "./comparison";
import type { GameModeInfo, InGame, Program } from "./gameMode";
import type { Found, StartupInfo } from "./maintenance";
import type { Entry, TweakId, TweaksInfo, TweakStatus } from "./tweaks";
import type { BenchInfo, BenchPc } from "./useBench";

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
        id: "exemplo",
        vendor: "nvidia",
        source: missing ? "windows" : "driver",
        integrated: false,
        name: "Placa de exemplo",
        usage_pct: missing ? null : gpuUse,
        temperature_c: gpuTemp,
        temperature_max_c: 87,
        core_clock_mhz: missing ? null : 1900,
        memory_clock_mhz: missing ? null : 8000,
        vram_used_bytes: missing ? null : 5.6 * GB,
        vram_total_bytes: missing ? null : 8 * GB,
        fan_pct: missing ? null : 30,
        fan_rpm: missing ? null : 1450,
        power_w: missing ? null : 60,
        power_limit_w: missing ? null : 115,
      },
    ],
    disks: [
      {
        name: "0 C:",
        active_pct: 4,
        read_bytes_per_s: 2e6,
        write_bytes_per_s: 5e5,
        health: {
          state: "ready",
          temperature_c: 41,
          used_pct: 3,
          spare_pct: 100,
          power_on_hours: 2310,
          written_bytes: 12.4e12,
          failing: false,
        },
      },
    ],
    networks: [{ name: "Rede", received_bytes_per_s: 1e6, sent_bytes_per_s: 1e5 }],
    board:
      cpuTemp == null
        ? { state: "needs_service", chip: null, temperatures: [], fans: [], voltages: [] }
        : {
            state: "ready",
            chip: "Chip de exemplo",
            temperatures: [{ name: "Sensor 1", value: 36 }],
            fans: [
              { name: "Ventoinha 1", value: 780 },
              { name: "Ventoinha 2", value: 1130 },
            ],
            voltages: [{ name: "3,3 V", value: 3.31 }],
          },
    fps_state: "needs_permission",
    fps: null,
  };
}

/** Uma AMD dedicada e uma Intel integrada, que não têm as mesmas leituras. */
function twoCards(data: Snapshot): Snapshot {
  const [card] = data.gpus;
  const amd = {
    ...card,
    id: "amd",
    vendor: "amd" as const,
    name: "AMD Radeon de exemplo",
    temperature_max_c: null,
    fan_pct: null,
    power_limit_w: null,
  };
  const intel = {
    ...amd,
    id: "intel",
    vendor: "intel" as const,
    name: "Intel de exemplo",
    integrated: true,
    usage_pct: 3,
    temperature_c: 48,
    core_clock_mhz: 350,
    memory_clock_mhz: null,
    vram_used_bytes: null,
    vram_total_bytes: null,
    fan_rpm: null,
    power_w: null,
  };
  return { ...data, gpus: [amd, intel] };
}

export function demoHour(state: string): Snapshot[] {
  const target =
    { atencao: [76, 88], quente: [90, 97], semplaca: [null, null] }[state] ?? [54, 31];
  const now = Date.now();
  const hour = Array.from({ length: 3600 }, (_, i) => {
    const rise = 1 / (1 + Math.exp((3000 - i) / 120));
    const mix = (from: number, to: number | null) =>
      to == null ? null : from + (to - from) * rise + 3 * Math.sin(i / 90);
    const data = example({
      t: now - (3599 - i) * 1000,
      cpuTemp: state === "semleitura" ? null : 61 + 4 * Math.sin(i / 200),
      gpuTemp: mix(50, target[0]),
      gpuUse: mix(25, target[1]),
      cpuUse: 22 + 12 * Math.sin(i / 40),
    });
    return state === "duasplacas" ? twoCards(data) : data;
  });
  return state === "comecando" ? hour.slice(-720) : hour;
}

/** `?historico=cheio|novo|vazio|sosemplaca`: o arquivo de history.rs, com um buraco enquanto o PC dormiu. */
export function demoHistory(state: string, hours: number): string {
  if (state === "vazio") return "";
  const now = Math.floor(Date.now() / 60_000) * 60_000;
  const count = Math.min(hours * 60, state === "novo" ? 25 : Infinity);
  const values = (value: number, spread: number) => [value, value - spread, value + spread];
  const lines = [JSON.stringify({ gpu: example({}).gpus[0].id, cpu_max: 95, gpu_max: 84 })];
  for (let ago = count; ago > 0; ago -= 1) {
    const at = (now - ago * 60_000) % 86_400_000;
    // Jogando perto da hora da partida de `demoSessions`.
    const today = ago % 1440;
    const playing = 1 / (1 + Math.exp((Math.abs(today - 40) - 36) / 2));
    if (today > 600 && today < 900) continue;
    const wave = Math.sin(ago / 47) * 2 + Math.sin(at / 9e6);
    lines.push(
      JSON.stringify([
        now - ago * 60_000,
        state === "sosemplaca" ? null : values(45 + wave + 31 * playing, 2),
        values(52 + wave * 1.5 + 18 * playing, 5),
        state === "sosemplaca" ? null : values(6 + wave + 88 * playing, 3),
        values(14 + wave * 2 + 32 * playing, 8),
        values(48 + wave + 20 * playing, 1),
      ]),
    );
  }
  return lines.join("\n");
}

/** `?overlay=` com uma situação de `panel.ts`. */
export function demoPanel(situation: Situation, fahrenheit = false): PanelInfo {
  const base: Metric[] = ["fps", "average", "low_1", "low_01", "cpu_temperature", "gpu_temperature"];
  const compact: Metric[] = [...base, "frame_time", "cpu_usage", "gpu_usage", "vram", "memory"];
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
    items: { line: base, compact, text: base, full: all, bar: all },
    fahrenheit,
    mark: false,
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
      { action: "toggle_recording", hotkey: key(119), state: "active" },
      { action: "mark", hotkey: key(121), state: "active" },
      { action: "save_numbers", hotkey: key(122), state: "active" },
    ],
    hotkeys_in_game: true,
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
    mark: config.mark,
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

/** A `key` é a mesma das partidas de `demoSessions`. */
export const demoMyGames: MyGame[] = [
  ["Jogo de exemplo", "Jogo de exemplo", true],
  ["jogo novo", "Jogo novo de exemplo", true],
  ["jogo apagado", "Jogo apagado de exemplo", false],
].map(([key, name, exists], index) => ({
  key: String(key),
  name: String(name),
  path: `C:\\Jogos\\Exemplo ${index + 1}\\exemplo.exe`,
  game: true,
  exists: Boolean(exists),
}));

export const demoGameOptions: GameOptionsInfo = {
  on: true,
  record: false,
  limit_s: null,
  warn_hot: true,
  protected: false,
};

export function demoOpenPrograms(hidden: boolean): OpenProgram[] {
  const make = (
    name: string,
    kind: OpenProgram["kind"],
    windows: number,
    [cpu_pct, memory, gpu_pct]: [number, number, number | null],
    minimized = false,
  ): OpenProgram => ({
    name,
    path: `C:\\exemplo\\${name}.exe`,
    kind,
    pid: 1,
    windows,
    minimized,
    cpu_pct,
    memory_bytes: memory * GB,
    gpu_pct,
    refused: false,
  });
  const shown = [
    make("Jogo de exemplo", "game", 1, [38, 9.2, 94]),
    make("Segundo exemplo", "maybe_game", 1, [6, 2.1, 3]),
    make("Navegador de exemplo", "app", 14, [4, 2.8, 1]),
    make("Conversa de exemplo", "app", 1, [2, 0.6, 1]),
    make("Música de exemplo", "app", 1, [1, 0.4, 0], true),
  ];
  return hidden ? [...shown, make("Serviço de exemplo", "app", 0, [0, 0.02, null])] : shown;
}

export const demoGames: PanelGame[] = [
  { path: "C:\\exemplo\\1.exe", name: "Jogo de exemplo", on: true, protected: false, game: true },
  { path: "C:\\exemplo\\2.exe", name: "Segundo exemplo", on: false, protected: false, game: true },
  { path: "C:\\exemplo\\3.exe", name: "Exemplo protegido", on: false, protected: true, game: true },
  { path: "C:\\exemplo\\4.exe", name: "Programa de exemplo", on: false, protected: false, game: false },
];

const demoPc: PcSetup = {
  cpu: "AMD Ryzen 5 5600 6-Core Processor",
  gpu: "NVIDIA GeForce RTX 4060",
  memory_bytes: 16 * GB,
  memory_speed: 3200,
};
const demoChart = (base: number, phase: number) =>
  Array.from({ length: 100 }, (_, i) => {
    const wave = Math.sin(i * 0.9 + phase) * 0.05 + Math.sin(i * 0.31 + phase * 2) * 0.07;
    return base * (1 + wave + ((i + Math.round(phase * 7)) % 23 === 9 ? 0.3 : 0));
  });

const demoWorst = (base: number, phase: number) =>
  Array.from({ length: 144 }, (_, i) => {
    const wave = Math.sin(i * 0.12 + phase) * 0.08 + Math.sin(i * 1.7 + phase) * 0.05;
    return base * (1.15 + wave + ((i * 7 + Math.round(phase)) % 41 < 2 ? 0.75 : 0));
  });

/** Um resultado por peça, `gain` vezes o de referência. */
export function demoOutcomes(id: number, gain: number, note = ""): Outcome[] {
  const range = (average: number, max: number): Range => ({ average, max });
  const make = (score: Score, chart: number, rest: Partial<Omit<Outcome, "part">>): Outcome => ({
    id,
    version: 1,
    device: null,
    chart: demoChart(chart, gain * 9),
    worst: score.part === "gpu" ? demoWorst(chart, gain * 90) : [],
    temperature_c: null,
    clock_mhz: null,
    power_w: null,
    pc: demoPc,
    note,
    ...score,
    ...rest,
  });
  return [
    make({ part: "cpu", all_points: 4820 * gain, one_points: 812 * gain }, 4820 * gain, {
      temperature_c: range(74, 78),
      clock_mhz: range(4450, 4600),
      power_w: range(74, 76),
    }),
    make(
      { part: "gpu", points: 7310 * gain, average_fps: 96 * gain, low_1pct_fps: 71 * gain },
      10.4 / gain,
      {
        device: demoPc.gpu,
        temperature_c: range(64, 68),
        clock_mhz: range(2715, 2790),
        power_w: range(112, 115),
      },
    ),
    make({ part: "memory", read_gb_s: 38.4, latency_ns: 78 }, 38.4, {}),
    make({ part: "disk", read_mb_s: 3150 * gain, write_mb_s: 2480 }, 3150 * gain, {
      device: "Disco de exemplo",
    }),
  ];
}

/** `?testes=lista|vazio|rodando|acaba|quente`, com `&peca=gpu` para abrir uma peça. */
export function demoBench(state: string): { info: BenchInfo; pc: BenchPc } {
  const day = 86_400_000;
  const now = Date.now();
  const results =
    state === "vazio"
      ? []
      : [
          ...demoOutcomes(now, 1, "Driver novo da placa de vídeo"),
          ...demoOutcomes(now - 15 * day, 0.96),
          ...demoOutcomes(now - 24 * day, 0.955, "Limpeza das ventoinhas"),
          ...demoOutcomes(now - 39 * day, 0.92),
          ...demoOutcomes(now - 55 * day, 0.93, "Primeiro teste"),
        ];
  const seconds: BenchInfo["seconds"] = [
    ["cpu", 60.5],
    ["gpu", 67],
    ["memory", 21],
    ["disk", 24],
  ];
  const sensor = (value: number, average: number, max: number) => ({
    now: value,
    range: { average, max },
  });
  const run: Run = {
    queue: seconds.map(([part, time], index) => ({
      part,
      seconds: time,
      score: index ? null : demoOutcomes(0, 1)[0],
    })),
    current: 1,
    elapsed_s: 97,
    total_s: 172.5,
    phase: "scene",
    value: 10.6,
    chart: demoChart(10.4, 1.3).slice(0, 51),
    frame_ms: { average: 10.5, max: 14.2 },
    temperature_c: sensor(66, 62, 66),
    clock_mhz: sensor(2715, 2708, 2790),
    power_w: sensor(112, 111, 115),
    fan_pct: sensor(58, 52, 58),
  };
  return {
    info: {
      seconds,
      results,
      view: {
        run: state === "rodando" || state === "acaba" ? run : null,
        end: state === "quente" ? { kind: "too_hot", part: "gpu" } : null,
      },
    },
    pc: { pc: demoPc, disk: "Disco de exemplo" },
  };
}

/** `?ia=desligado|lista|passos|falhou|pedido|plano|plano-sem-ponto` */
export function demoAi(state: string): AiInfo {
  const at = Date.now();
  const waiting = state === "passos" || state === "falhou";
  const make = (kind: AiApp["kind"], name: string, now: AiApp["state"]): AiApp => ({
    kind,
    name,
    two: kind === "codex",
    state: waiting ? "waiting" : now,
    configured:
      ["claude", "claude_code", "codex"].includes(kind) &&
      state !== "falhou" &&
      (waiting || now !== "free"),
    seen: now === "connected" && !waiting ? { at, what: "sensors", name: "claude-ai" } : null,
  });
  return {
    on: state !== "desligado",
    problem: null,
    command: "C:\\Coolhead\\coolhead-mcp.exe",
    apps: [
      make("claude", "Claude (aplicativo)", "connected"),
      make("claude_code", "Claude Code", "waiting"),
      make("codex", "ChatGPT e Codex", "free"),
      make("openbot", "OpenBot", "free"),
      make("other", "Outra IA", "free"),
    ],
    request:
      state === "pedido"
        ? {
            id: at,
            kind: "claude",
            name: "claude-ai",
            ask: "test",
            parts: ["cpu", "gpu"],
            seconds: 127.5,
            reason: "Você disse que o jogo trava quando a placa esquenta.",
          }
        : state.startsWith("plano")
          ? {
              id: at,
              kind: "claude",
              name: "claude-ai",
              ask: "plan",
              protection_off: state === "plano-sem-ponto",
              items: [
                { tweak: "mouse", reason: "Você disse que a mira anda diferente quando mexe rápido." },
                { tweak: "janela", reason: "O jogo que você citou roda em janela e usa DirectX 11." },
                { tweak: "entrega", reason: "Você joga online, e o PC pode estar enviando atualizações para outros." },
              ],
            }
          : null,
  };
}

/** O PC de exemplo. Só fora do aplicativo. */
/** `?jogos=nenhum|vazio|aberto|permissao|gravando|resumo|semfps` */
export function demoSessions(state: string): SessionsInfo {
  const now = Date.now();
  const game = "Jogo de exemplo";
  const make = (name: string, hoursAgo: number, minutes: number, low: number | null, rest: Partial<Played> = {}) => {
    const ended = now - hoursAgo * 3_600_000;
    const average = low && low * 1.3;
    return {
      id: ended - minutes * 60_000,
      ended_ms: ended,
      game: { name, path: null },
      recorded: false,
      duration_s: minutes * 60,
      average_fps: average,
      low_1pct_fps: low,
      cpu: { celsius: 78, at_ms: ended - 2_400_000 },
      gpu: { celsius: 74, at_ms: ended - 800_000 },
      worst: average ? demoWorst(1000 / average, 90) : [],
      key: name,
      record_over: null,
      note: "",
      ...rest,
    } satisfies Played;
  };
  const rows = [
    make(game, 0.02, 72, state === "semfps" ? null : 101, { record_over: state === "semfps" ? null : 96 }),
    make("Corrida de exemplo", 5, 38, 71),
    make(game, 6, 5, 101, { recorded: true, record_over: 96, note: "Sombras no médio" }),
    make(game, 27, 5, 84, { recorded: true, note: "Gráficos no alto" }),
    make(game, 51, 64, 96),
    make("Jogo sem leitura", 80, 25, null),
  ];
  const quiet: Now = {
    game: null,
    recording: null,
    fps_state: "ready",
    finished: null,
    problem: null,
    revision: 0,
  };
  const recording = { game, elapsed_s: 134, limit_s: 300, marks: 1, fps: 142 };
  const open = { name: game, path: game, limit_s: null, seconds: 760, fps: 142 };
  const changes: Record<string, Partial<Now>> = {
    aberto: { game: open },
    permissao: { game: { ...open, fps: null }, fps_state: "needs_permission" },
    gravando: { game: open, recording },
    resumo: { finished: rows[0].id },
    semfps: { finished: rows[0].id },
  };
  return { now: { ...quiet, ...changes[state] }, rows: state === "vazio" ? [] : rows };
}

/** Uma gravação de 5 minutos, com dois engasgos. */
export function demoRecording(played: Played): Opened {
  const count = 300;
  const average = played.average_fps ?? 120;
  const wave = (i: number, size: number) => Math.sin(i / 11 + average) * size + Math.sin(i / 3.7) * size * 0.5;
  const curve = (value: (i: number) => number | null): Curve =>
    Array.from({ length: count }, (_, i) => [((i + 0.5) * played.duration_s) / count, value(i)]);
  const stutter = (i: number) => (i === 62 || i === 160 ? 2.4 : 1);
  const range = (middle: number, max: number): Range => ({ average: middle, max });
  return {
    id: played.id,
    note: played.note,
    duration_s: played.duration_s,
    end: "time_limit",
    stats: {
      average_fps: average,
      low_1pct_fps: played.low_1pct_fps,
      low_01pct_fps: average * 0.5,
      cpu_usage_pct: range(48, 73),
      cpu_temperature_c: range(71, 76),
      cpu_clock_mhz: range(4100, 4300),
      gpu_usage_pct: range(96, 99),
      gpu_temperature_c: range(average / 2, average / 2 + 4),
      gpu_clock_mhz: range(1905, 1950),
    },
    marks_s: [160],
    frame_ms: curve((i) => (1000 / average + wave(i, 0.7)) * stutter(i)),
    fps: curve((i) => (average + wave(i, 5)) / stutter(i)),
    cpu_temperature_c: curve((i) => 71 + wave(i, 2)),
    gpu_temperature_c: curve((i) => (i > 120 && i < 140 ? null : average / 2 + wave(i, 1.5))),
    cpu_usage_pct: curve((i) => 48 + wave(i, 12)),
    gpu_usage_pct: curve((i) => Math.min(99, 95 + wave(i, 3))),
  };
}
export function demoBeforeAfter(first: Played, second: Played): BeforeAfter {
  const [before, after] = [demoRecording(first), demoRecording(second)];
  const change = (a: number | null, b: number | null): Change => {
    const difference = (b ?? 0) - (a ?? 0);
    const percent = (difference / (a || 1)) * 100;
    const verdict = Math.abs(percent) < 3 ? "same" : percent > 0 ? "better" : "worse";
    return { difference, percent, verdict };
  };
  const [a, b] = [before.stats, after.stats];
  return {
    before,
    after,
    change: {
      average_fps: change(a.average_fps, b.average_fps),
      low_1pct_fps: change(a.low_1pct_fps, b.low_1pct_fps),
      low_01pct_fps: change(a.low_01pct_fps, b.low_01pct_fps),
      gpu_temperature_c: 5,
      very_different_durations: false,
      pc_changed: false,
    },
  };
}

export const EXAMPLE_INFO: SystemInfo = {
  os: "Windows 11",
  cpu: {
    name: "AMD Ryzen 5 5600 6-Core Processor",
    vendor: "AMD",
    family: null,
    model: null,
    stepping: null,
    cores: 6,
    threads: 12,
    base_clock_mhz: null,
    socket: "AM4",
    l2_kb: null,
    l3_kb: null,
    instructions: [],
  },
  board: null,
  bios: null,
  memory_modules: [0, 1].map((slot) => ({
    slot: `DIMM ${slot}`,
    manufacturer: null,
    part_number: null,
    capacity_bytes: 8 * 2 ** 30,
    configured_speed: 2133,
    rated_speed: 3200,
    voltage_mv: null,
  })),
  gpus: [
    {
      id: "exemplo",
      vendor: "nvidia",
      integrated: false,
      name: "NVIDIA GeForce RTX 4060",
      driver: null,
      vbios: null,
      cores: null,
      vram_bytes: 8 * 2 ** 30,
      memory_bus_bits: null,
    },
  ],
  disks: [{ number: 0, model: "SSD de exemplo", size_bytes: 500e9, bus: "NVMe", kind: "SSD" }],
  warnings: [],
};

export function demoInfo(state: string | null): SystemInfo {
  if (state === "intel") {
    const cpu = { ...EXAMPLE_INFO.cpu, name: "Intel de exemplo", vendor: "GenuineIntel", socket: null };
    return { ...EXAMPLE_INFO, cpu };
  }
  if (state !== "duasplacas") return EXAMPLE_INFO;
  const [card] = EXAMPLE_INFO.gpus;
  return {
    ...EXAMPLE_INFO,
    gpus: [
      { ...card, id: "amd", vendor: "amd", name: "AMD Radeon de exemplo" },
      { ...card, id: "intel", vendor: "intel", integrated: true, name: "Intel de exemplo", vram_bytes: null },
    ],
  };
}

/** `?otimizar=`: lista, nada, mudou, vigia, energia, sem-placa, duas-placas, sem-suporte, recuperado, sem-ponto, outro. */
export function demoTweaks(state: string): TweaksInfo {
  const ago = (minutes: number) => Date.now() - minutes * 60_000;
  const items: TweakStatus[] = [
    { tweak: "modo-jogo", now: { number: 1 }, on: true, changed: false },
    { tweak: "gravacao", now: { number: 0 }, on: false, changed: false },
    { tweak: "mouse", now: { mouse: [6, 10, 1] }, on: false, changed: false },
    { tweak: "janela", now: "missing", on: false, changed: false },
    { tweak: "recomendacoes", now: "missing", on: false, changed: false },
    { tweak: "extensoes", now: { number: 0 }, on: false, changed: false },
    { tweak: "finalizar-tarefa", now: "missing", on: false, changed: false },
    { tweak: "animacoes", now: { number: 1 }, on: false, changed: false },
    { tweak: "ipv4", now: "missing", on: false, changed: false },
    { tweak: "entrega", now: "missing", on: false, changed: false },
    { tweak: "diagnostico", now: "missing", on: false, changed: false },
    { tweak: "atividades", now: { number: 0 }, on: false, changed: false },
    { tweak: "localizacao", now: "missing", on: false, changed: false },
    { tweak: "anuncios", now: "missing", on: false, changed: false },
    { tweak: "placa-energia", now: { number: 115_000 }, on: false, changed: false },
    { tweak: "placa-clock", now: "missing", on: false, changed: false },
  ];
  const entries: Entry[] = [
    { tweak: "modo-jogo", before: "missing", after: { number: 1 }, at: ago(9), state: "on", until: null },
    {
      tweak: "gravacao",
      before: { number: 1 },
      after: { number: 0 },
      at: ago(9000),
      state: "undone",
      until: ago(8000),
    },
  ];
  const info: TweaksInfo = {
    items,
    entries,
    restore_point: ago(10),
    card: {
      name: "NVIDIA GeForce RTX 4060",
      power: { min: 95_000, max: 110_000, step: 5000, suggested: 100_000 },
      clock: { min: 2175, max: 2790, step: 15, suggested: 2790 },
      offset: null,
      fan: null,
    },
    recovered: state === "recuperado",
  };
  if (state === "vigia") {
    const now = { number: 60 };
    entries.unshift(
      { tweak: "placa-ventoinha", before: "missing", after: now, at: ago(3), state: "on", until: null },
      { tweak: "placa-nucleo", before: "missing", after: { number: 45 }, at: ago(400), state: "ended", until: ago(390), why: "hot" },
    );
    const card = info.card && {
      ...info.card,
      offset: { min: 15, max: 90, step: 15, suggested: 45 },
      fan: { min: 40, max: 100, step: 5, suggested: 60 },
    };
    items.push(
      { tweak: "placa-nucleo", now: "missing", on: false, changed: false },
      { tweak: "placa-ventoinha", now, on: true, changed: false },
    );
    return { ...info, card };
  }
  if (state === "nada") {
    const off = items.map((item) => ({ ...item, on: false }));
    return { ...info, items: off, entries: [], restore_point: null };
  }
  if (state === "outro") {
    const mouse: TweakStatus = { tweak: "mouse", now: { mouse: [4, 8, 2] }, on: true, changed: true };
    const before = { mouse: [6, 10, 1] } as Entry["before"];
    entries.unshift({ ...entries[0], tweak: "mouse", before, after: { mouse: [0, 0, 0] }, at: ago(8) });
    return { ...info, items: items.map((item) => (item.tweak === "mouse" ? mouse : item)) };
  }
  if (state === "energia") {
    const power = { number: 100_000 };
    const clock = { number: 2790 };
    entries.unshift(
      { tweak: "placa-energia", before: { number: 115_000 }, after: power, at: ago(900), state: "on", until: null },
      { tweak: "placa-clock", before: "missing", after: clock, at: ago(900), state: "on", until: null },
    );
    const on: Partial<Record<TweakId, Partial<TweakStatus>>> = {
      "placa-energia": { now: power, on: true },
      "placa-clock": { now: clock, on: true, unsure: true },
    };
    return { ...info, items: items.map((item) => ({ ...item, ...on[item.tweak] })) };
  }
  if (state === "sem-placa" || state === "duas-placas" || state === "sem-suporte") {
    const rest = { ...info, items: items.filter(({ tweak }) => !tweak.startsWith("placa")) };
    if (state === "sem-suporte") return { ...rest, card: info.card && { ...info.card, power: null, clock: null } };
    return { ...rest, card: null, no_card: state === "duas-placas" ? "many" : "none" };
  }
  return info;
}

export function demoStartup(): StartupInfo {
  const GB = 1024 ** 3;
  const program = (name: string, file: string, on: boolean, memory: number | null, shared = false) => ({
    id: `${shared ? "Todos\\" : ""}Run\\${name}`,
    name,
    path: `C:\\Exemplo\\${file}.exe`,
    on,
    shared,
    memory_bytes: memory && memory * GB,
  });
  return {
    programs: [
      program("Chat de voz", "chat", true, 0.6),
      program("Loja de jogos", "loja", false, 0.3),
      program("Música", "musica", false, null),
      program("Nuvem de arquivos", "onedrive", true, 0.3),
      program("Controle de áudio", "wavelink", true, null, true),
    ],
    changes: [
      { id: "Run\\Loja de jogos", name: "Loja de jogos", on: false, at: Date.now() - 300_000, until: null },
    ],
  };
}

export function demoCleanup(): Found[] {
  const file = (index: number): [string, number] => [
    `C:\\Exemplo\\Temp\\pasta-${index}`,
    (900 - index * 60) * 1024 ** 2,
  ];
  return [
    { group: "temp", bytes: 3.1 * 1024 ** 3, total: 212, items: Array.from({ length: 12 }, (_, i) => file(i)) },
    {
      group: "reports",
      bytes: 0.4 * 1024 ** 3,
      total: 1,
      items: [["C:\\Exemplo\\CrashDumps\\programa.dmp", 0.4 * 1024 ** 3]],
    },
  ];
}

/** `?modo=`: pronto, ligado, vazio, recuperado. */
export function demoGameMode(state: string): GameModeInfo {
  const GB = 1024 ** 3;
  const program = (name: string, memory: number, close: boolean) => ({
    path: `C:\\Exemplo\\${name}.exe`,
    name,
    close,
    memory_bytes: memory * GB,
  });
  const programs = [
    program("Navegador", 2.8, true),
    program("Loja de jogos", 0.3, true),
    program("Chat de voz", 0.6, false),
  ];
  const game = { path: "C:\\Exemplo\\jogo.exe", name: "Jogo de exemplo" };
  const other = { path: "C:\\Exemplo\\corrida.exe", name: "Corrida de exemplo" };
  const empty = state === "vazio";
  return {
    on: !empty,
    priority: true,
    power: true,
    has_plan: true,
    programs: empty ? [] : programs,
    games: empty
      ? []
      : [
          { ...game, on: true },
          { ...other, on: false },
        ],
    active:
      state === "ligado"
        ? {
            game,
            since_ms: Date.now() - 1_260_000,
            priority: "refused",
            power: "on",
            programs: [
              { ...programs[0], state: "closed" },
              { ...programs[1], state: "stayed" },
            ],
            ready: true,
          }
        : null,
    working: false,
    recovered: state === "recuperado",
    problem: null,
  };
}
/** `?fundo=`: vazio, livre. */
export const demoBackground = (state: string): InGame | null => {
  if (state === "vazio") return null;
  const heavy = (name: string, cpu_pct: number, can_close: boolean) => ({
    path: `C:\\Exemplo\\${name}.exe`,
    name,
    cpu_pct,
    memory_bytes: 2 ** 30,
    can_close,
  });
  return {
    game: "Jogo de exemplo",
    programs:
      state === "livre"
        ? []
        : [heavy("Gravador", 8.4, true), heavy("Antivírus de exemplo", 3.1, false), heavy("Música", 1.2, true)],
  };
};
export const demoPrograms = (): Program[] =>
  demoGameMode("").programs.map((program) => ({ ...program, name: `${program.name} 2`, path: `${program.path}2` }));

/** `?comparar=`: andamento, ajuste, pronto, igual. */
export function demoComparison(state: string): ComparisonInfo {
  const side = (
    fps: number[],
    low: number[],
    lowest: number[],
    heat: number[],
    watts: number[],
    usage: number,
  ): Measure[] =>
    fps.map((average_fps, index) => ({
      average_fps,
      low_1pct_fps: low[index],
      low_01pct_fps: lowest[index],
      gpu_celsius: heat[index],
      gpu_watts: watts[index],
      gpu_usage: usage,
    }));
  const test: Test = {
    id: Date.now() - 1_200_000,
    subject: { kind: "game-mode" },
    game: { path: "C:\\Exemplo\\jogo.exe", name: "Jogo de exemplo" },
    with_first: false,
    without: side([117, 118, 119], [82, 84, 86], [48, 52, 56], [67, 68, 69], [104, 105, 107], 78),
    with: side([126, 127, 128], [90, 92, 94], [50, 54, 58], [68, 69, 70], [106, 108, 109], 82),
    what: { kind: "game-mode", list: { priority: true, power: true, closed: ["Navegador", "Loja de jogos"] } },
  };
  const same: Test = {
    ...test,
    id: test.id - 9_000_000,
    subject: { kind: "tweaks", tweaks: ["placa-energia"] },
    without: side([116, 118, 120], [82, 84, 86], [48, 52, 56], [67, 68, 69], [113, 114, 115], 98),
    with: side([115, 117, 119], [81, 84, 87], [49, 53, 57], [62, 63, 64], [98, 99, 100], 98),
    what: {
      kind: "tweaks",
      list: [{ tweak: "placa-energia", before: { number: 115_000 }, after: { number: 100_000 } }],
    },
  };
  const quiet: ComparisonInfo = { open: null, next: null, now: null, done: [], note: null };
  if (state === "andamento") {
    const open = { ...test, without: test.without.slice(0, 2), with: [] };
    return { ...quiet, open, next: false, now: false, done: [same] };
  }
  if (state === "ajuste") return { ...quiet, open: { ...same, with: [] }, next: true, now: false };
  return state === "pronto" || state === "igual" ? { ...quiet, done: state === "igual" ? [same, test] : [test, same] } : quiet;
}
