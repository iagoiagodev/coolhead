// Tela provisória, só para provar que os dados chegam.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import type { Snapshot, SystemInfo } from "./types";

const NONE = "sem leitura";
const show = (value: number | null | undefined, unit: string, digits = 0) =>
  value == null ? NONE : `${value.toFixed(digits)}${unit}`;
const gib = (bytes: number | null | undefined) => (bytes == null ? null : bytes / 1024 ** 3);
const join = (...parts: (string | null | undefined)[]) => parts.filter(Boolean).join(" ") || NONE;

const CPU_DRIVER = {
  ready: NONE,
  not_installed: "falta instalar o driver PawnIO",
  needs_admin: "abra o app como administrador",
  unsupported_cpu: "processador ainda não suportado",
  failed: "o driver não respondeu",
};
const FPS = {
  off: "desligado",
  ready: "nenhum jogo aberto",
  needs_permission: "abra o app como administrador",
  failed: "o medidor de FPS parou",
};

function Rows({ title, rows }: { title: string; rows: [string, string][] }) {
  return (
    <section>
      <h2>{title}</h2>
      <dl>
        {rows.map(([label, value], index) => (
          <div key={`${label}-${index}`}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

export function App() {
  const [data, setData] = useState<Snapshot | null>(null);
  const [info, setInfo] = useState<SystemInfo | null>(null);
  const [sensorError, setSensorError] = useState<string | null>(null);
  const [infoError, setInfoError] = useState<string | null>(null);

  useEffect(() => {
    const listeners = [
      listen<Snapshot>("snapshot", (event) => {
        setData(event.payload);
        setSensorError(null);
      }),
      listen<string>("sensor-error", (event) => setSensorError(event.payload)),
    ];
    invoke<SystemInfo>("system_info").then(setInfo, (reason) => setInfoError(String(reason)));
    return () => listeners.forEach((listener) => void listener.then((stop) => stop()));
  }, []);

  return (
    <main>
      <h1>pcmon (protótipo)</h1>
      {sensorError && <p role="alert">Erro ao ler os sensores: {sensorError}</p>}
      {infoError && <p role="alert">Erro ao ler as informações do PC: {infoError}</p>}
      {!data && !sensorError && <p>Lendo sensores...</p>}
      <div className="grid">
        {data && (
          <>
            <Rows
              title="Processador"
              rows={[
                ["Uso", show(data.cpu.usage_pct, "%")],
                ["Velocidade", show(data.cpu.clock_mhz, " MHz")],
                [
                  "Temperatura",
                  data.cpu.temperature_c == null
                    ? CPU_DRIVER[data.cpu.driver]
                    : show(data.cpu.temperature_c, " °C"),
                ],
                ["Consumo", show(data.cpu.power_w, " W")],
              ]}
            />
            <Rows
              title="Jogo"
              rows={
                data.fps
                  ? [
                      ["Programa", data.fps.app],
                      ["FPS", show(data.fps.fps, "")],
                      ["Tempo de quadro", show(data.fps.frame_time_ms, " ms", 1)],
                      ["1% mais lento", show(data.fps.low_1pct_fps, " FPS")],
                    ]
                  : [["FPS", FPS[data.fps_state]]]
              }
            />
            <Rows
              title="Memória"
              rows={[
                ["Em uso", show(gib(data.memory.used_bytes), " GB", 1)],
                ["Total", show(gib(data.memory.total_bytes), " GB", 1)],
              ]}
            />
            {data.gpus.map((gpu, index) => (
              <Rows
                key={index}
                title={gpu.name}
                rows={[
                  ["Uso", show(gpu.usage_pct, "%")],
                  ["Temperatura", show(gpu.temperature_c, " °C")],
                  ["Velocidade", show(gpu.core_clock_mhz, " MHz")],
                  ["Consumo", show(gpu.power_w, " W")],
                  ["Memória de vídeo", show(gib(gpu.vram_used_bytes), " GB", 1)],
                  ["Ventoinha", show(gpu.fan_pct, "%")],
                ]}
              />
            ))}
            <Rows
              title="Atividade dos discos"
              rows={data.disks.map((disk) => [disk.name, show(disk.active_pct, "%")])}
            />
          </>
        )}
        {info && (
          <Rows
            title="Este PC"
            rows={[
              ["Windows", join(info.os)],
              ["Processador", join(info.cpu.name)],
              ["Placa-mãe", join(info.board?.manufacturer, info.board?.product)],
              ["BIOS", join(info.bios?.version)],
              ...info.memory_modules.map((module): [string, string] => [
                `RAM ${module.slot ?? ""}`,
                join(
                  module.manufacturer,
                  show(gib(module.capacity_bytes), " GB"),
                  show(module.configured_speed, " MT/s"),
                ),
              ]),
              ...info.disks.map((disk): [string, string] => [
                join(disk.bus, disk.kind),
                join(disk.model),
              ]),
            ]}
          />
        )}
      </div>
    </main>
  );
}
