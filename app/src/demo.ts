// Dados de EXEMPLO, só para os testes e para ver a tela no navegador com `npm run dev`
// (`?estado=ok|atencao|quente|semleitura|carregando`). O app de verdade nunca usa isto.
import type { Snapshot } from "./types";

const GB = 1024 ** 3;

interface Options {
  t?: number;
  gpuTemp?: number | null;
  gpuUse?: number | null;
  cpuUse?: number;
}

export function example({ t = 0, gpuTemp = 54, gpuUse = 31, cpuUse = 22 }: Options): Snapshot {
  const missing = gpuTemp == null;
  return {
    timestamp_ms: t,
    cpu: {
      usage_pct: cpuUse,
      clock_mhz: 4100,
      threads: [],
      temperature_c: null,
      power_w: null,
      driver: "needs_admin",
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
        vram_used_bytes: missing ? null : 2.4 * GB,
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
    { atencao: [76, 88], quente: [90, 97], semleitura: [null, null] }[state] ?? [54, 31];
  const now = Date.now();
  return Array.from({ length: 3600 }, (_, i) => {
    const rise = 1 / (1 + Math.exp((3000 - i) / 120));
    const mix = (from: number, to: number | null) =>
      to == null ? null : from + (to - from) * rise + 3 * Math.sin(i / 90);
    return example({
      t: now - (3599 - i) * 1000,
      gpuTemp: mix(50, target[0]),
      gpuUse: mix(25, target[1]),
      cpuUse: 22 + 12 * Math.sin(i / 40),
    });
  });
}
