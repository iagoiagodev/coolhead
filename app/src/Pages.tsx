import { useState } from "react";
import { THEMES, useSystemInfo, type Mode, type Sensors, type Settings } from "./hooks";
import { degrees, partStatus, trace } from "./logic";
import { ConnectAi } from "./ConnectAi";
import { HotkeySettings } from "./HotkeySettings";
import { PanelSettings } from "./PanelSettings";
import { Counter, Curve, Icon, Logo, Pills, STATE_ICONS, Switch, type IconName } from "./parts";
import { HAS_SOUNDS } from "./sounds";
import type { AiLink } from "./useAi";
import type { Panel } from "./usePanel";

const GB = 1024 ** 3;

interface AppearanceProps {
  sensors: Sensors;
  settings: Settings;
  shade: "claro" | "escuro";
  change: (part: Partial<Settings>) => void;
}

type Section = "aparencia" | "teclado" | "painel" | "conectar";
const SECTIONS: [Section & IconName, string][] = [
  ["aparencia", "Aparência"],
  ["teclado", "Atalhos"],
  ["painel", "Overlay"],
  ["conectar", "Conectar IA"],
];

export function SettingsPage(
  props: AppearanceProps & { panel: Panel; ai: AiLink; /** Abre na lista de jogos do overlay. */ onGames: boolean },
) {
  const { panel, ai, onGames, ...appearance } = props;
  const [section, setSection] = useState<Section>(onGames ? "painel" : "aparencia");
  return (
    <div className="page settings">
      <nav className="sections" aria-label="Ajustes">
        {SECTIONS.map(([id, name]) => (
          <button
            key={id}
            type="button"
            aria-current={section === id ? "page" : undefined}
            onClick={() => setSection(id)}
          >
            <Icon name={id} />
            {name}
          </button>
        ))}
      </nav>
      <div className="section">
        {section === "aparencia" && <Appearance {...appearance} />}
        {section === "teclado" && <HotkeySettings panel={panel} />}
        {section === "painel" && <PanelSettings panel={panel} start={onGames ? "jogos" : undefined} />}
        {section === "conectar" && <ConnectAi ai={ai} />}
      </div>
    </div>
  );
}

function Appearance(props: AppearanceProps) {
  const { settings, shade, change } = props;
  const { data, points, failed } = props.sensors;
  const status = partStatus("gpu", data, points, failed);
  const temperature = failed ? null : points.at(-1)?.gpuTemp;
  const line = trace(
    failed ? [] : points,
    (point) => point.gpuTemp,
    5 * 60_000,
    220,
    (celsius) => 78 - (Math.min(100, celsius) / 100) * 76,
  );
  const modes: [Mode, string][] = [
    ["automatico", "Automático"],
    ["claro", "Claro"],
    ["escuro", "Escuro"],
  ];
  return (
    <>
      <header>
        <h1>Aparência</h1>
        <Pills
          label="Claro ou escuro"
          options={modes}
          value={settings.mode}
          onChange={(mode) => change({ mode })}
        />
      </header>
      <fieldset className="themes" aria-label="Tema">
        {THEMES.map((theme) => (
          <label key={theme.id}>
            <div className="sample" data-tema={theme.id} data-modo={shade} aria-hidden="true">
              <b>{temperature == null ? "—" : `${degrees(temperature, settings.fahrenheit)}°${settings.fahrenheit ? "F" : ""}`}</b>
              <Logo theme={theme.id} shade={shade} size={40} />
              <svg viewBox="0 0 220 80" preserveAspectRatio="none">
                <Curve line={line} floor={80} />
              </svg>
              <span>
                <Icon name={STATE_ICONS[status.state]} size={18} />
                Placa de vídeo: {status.word}
              </span>
            </div>
            <div className="name">
              <input
                type="radio"
                name="tema"
                checked={settings.theme === theme.id}
                onChange={() => change({ theme: theme.id })}
              />
              <span>
                {theme.name}
                {"note" in theme && <small>{theme.note}</small>}
              </span>
            </div>
          </label>
        ))}
      </fieldset>
      <label className="option">
        <span>
          Temperatura em °C
          <small>Desligue para ver em °F</small>
        </span>
        <Switch checked={!settings.fahrenheit} onChange={(on) => change({ fahrenheit: !on })} />
      </label>
      <label className="option">
        <span>
          Animações
          <small>Desligam sozinhas quando o Windows está sem efeitos de animação</small>
        </span>
        <Switch checked={settings.animations} onChange={(animations) => change({ animations })} />
      </label>
      <label className="option">
        <span>
          Sons
          <small>
            {HAS_SOUNDS
              ? "Ao gravar, no fim de um teste e em um recorde"
              : "Os sons chegam em uma próxima versão. A sua escolha já fica guardada"}
          </small>
        </span>
        <Switch checked={settings.sounds} onChange={(sounds) => change({ sounds })} />
      </label>
    </>
  );
}

export function ThisPc({ sensors, openSensors }: { sensors: Sensors; openSensors: () => void }) {
  const { info, failed } = useSystemInfo();
  const join = (...parts: (string | number | null | undefined)[]) =>
    parts.filter((part) => part != null && part !== "").join(" ") || "—";
  const size = (bytes: number | null) => (bytes == null ? null : `${Math.round(bytes / GB)} GB`);

  const groups: [string, [string, string][]][] = info
    ? [
        [
          "Processador",
          [
            ["Modelo", join(info.cpu.name)],
            ["Núcleos", join(info.cpu.cores)],
            ["Threads", join(info.cpu.threads)],
            ["Soquete", join(info.cpu.socket)],
          ],
        ],
        ...info.gpus.map((gpu): [string, [string, string][]] => [
          "Placa de vídeo",
          [
            ["Modelo", join(gpu.name)],
            ["Memória", join(size(gpu.vram_bytes))],
            ["Driver", join(gpu.driver)],
          ],
        ]),
        [
          "Placa-mãe",
          [
            ["Fabricante", join(info.board?.manufacturer)],
            ["Modelo", join(info.board?.product)],
            ["BIOS", join(info.bios?.version)],
            ["Windows", join(info.os)],
          ],
        ],
        [
          "Memória",
          info.memory_modules.map((module) => [
            join(module.slot),
            join(
              module.manufacturer,
              size(module.capacity_bytes),
              module.configured_speed && `${module.configured_speed} MT/s`,
            ),
          ]),
        ],
        ["Discos", info.disks.map((disk) => [join(disk.bus, disk.kind), join(disk.model)])],
      ]
    : [];

  return (
    <div className="page">
      <header>
        <div>
          <h1>Meu PC</h1>
          <Counter sensors={sensors} open={openSensors} />
        </div>
      </header>
      {!info && (
        <p>{failed ? "Não consegui ler as informações do PC." : "Lendo as informações do PC..."}</p>
      )}
      <div className="specs">
        {groups.map(([title, rows], index) => (
          <section key={index}>
            <h2>{title}</h2>
            <dl>
              {rows.map(([label, value], row) => (
                <div key={row}>
                  <dt>{label}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </div>
  );
}
