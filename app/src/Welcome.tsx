import { useEffect, useRef, useState, type ReactNode } from "react";
import { deviceName } from "./bench";
import { useSystemInfo, type Sensors } from "./hooks";
import { answering, partStatus, readings } from "./logic";
import { Cunha } from "./parts";
import { useServiceState } from "./Service";
import { startWelcome } from "./opening";

const GB = 2 ** 30;

const clean = (...parts: (string | number | null | undefined | false)[]) =>
  parts.filter(Boolean).join(", ") || null;

/** A curva que entra pela direita e termina na boca. */
const LINE = Array.from({ length: 321 }, (_, i) => {
  const x = i * 4;
  const wave = Math.sin(x / 38) * 15 + Math.sin(x / 15 + 1) * 8;
  return `${i ? "L" : "M"}${x} ${(40 + wave).toFixed(1)}`;
}).join("");

/** A primeira vez que o app abre: mostra as peças conforme o PC responde, e depois entra sozinha. */
export function Welcome({ sensors, close }: { sensors: Sensors; close: () => void }) {
  const { info, failed } = useSystemInfo();
  const { data, points } = sensors;
  const cpu = partStatus("cpu", data, points, sensors.failed);
  const service = useServiceState();
  const turning = useRef(false);
  if (service === "turning_on") turning.current = true;
  // O serviço liga sozinho ao abrir, e a primeira leitura dele demora alguns segundos.
  const cpuLate =
    cpu.state === "carregando" ||
    !service ||
    service === "turning_on" ||
    (service === "current" && turning.current && !!cpu.canTurnOn);
  const waiting = (!info && !failed) || cpuLate;
  const [ready, setReady] = useState(false);
  const latestClose = useRef(close);
  latestClose.current = close;
  const flow = useRef<ReturnType<typeof startWelcome>>(null);
  useEffect(() => {
    flow.current = startWelcome(
      () => setReady(true),
      () => latestClose.current(),
    );
    return () => flow.current?.stop();
  }, []);
  useEffect(() => {
    if (!waiting) flow.current?.found(document.documentElement.dataset.movimento === "nao");
  }, [waiting]);

  const memory = info?.memory_modules.reduce((sum, module) => sum + (module.capacity_bytes ?? 0), 0);
  const speed = info?.memory_modules[0]?.configured_speed;
  const disk = info?.disks[0];
  const gpu = info?.gpus[0];
  const name = (part: "cpu" | "gpu", text: string | null | undefined) =>
    text && deviceName(part, { cpu: text } as Parameters<typeof deviceName>[1], text);
  const size = (bytes: number | null | undefined, unit = GB) =>
    bytes ? `${Math.round(bytes / unit)} GB` : null;
  const parts: [string, ReactNode][] = info
    ? [
        [
          "Processador",
          cpuLate ? null : cpu.canTurnOn ? (
            <span className="missing">Sem leitura. Dá para ligar no Início.</span>
          ) : (
            clean(name("cpu", info.cpu.name), info.cpu.cores && `${info.cpu.cores} ${info.cpu.cores === 1 ? "núcleo" : "núcleos"}`)
          ),
        ],
        ["Placa de vídeo", clean(name("gpu", gpu?.name), size(gpu?.vram_bytes))],
        ["Memória", clean(size(memory), speed && `${speed} MT/s`)],
        ["Disco", clean([disk?.kind, disk?.bus].filter(Boolean).join(" "), size(disk?.size_bytes, 1e9))],
      ]
    : [];
  const found = parts.filter(([, value]) => value);
  const count = data ? answering(readings(data)) : 0;

  return (
    <div className={ready ? "welcome ready" : waiting ? "welcome" : "welcome eating"}>
      <div className="meal">
        {!ready && (
          <svg className="food" width="1280" height="80" aria-hidden="true">
            <path d={LINE} />
          </svg>
        )}
        {/* Cada peça encontrada é uma mordida. */}
        <Cunha key={ready ? "pronto" : found.length} size={176} mouth="open" />
      </div>
      <h1>{ready ? (count ? `Pronto. ${count} sensores lendo.` : "Pronto.") : "Conhecendo seu PC"}</h1>
      <dl>
        {found.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <button type="button" className={ready ? "button large main" : "button large"} onClick={close}>
        {ready ? "Abrir o Coolhead" : "Pular"}
      </button>
    </div>
  );
}
