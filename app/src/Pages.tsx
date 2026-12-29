import { useState } from "react";
import { THEMES, useMainGpu, useSavedSwitch, useSystemInfo, type Mode, type Sensors, type Settings } from "./hooks";
import { boardFacts, degrees, diskFacts, gpuNames, partStatus, slowMemory, trace, untested } from "./logic";
import { ConnectAi } from "./ConnectAi";
import { HotkeySettings } from "./HotkeySettings";
import { PanelSettings } from "./PanelSettings";
import { Counter, Curve, Icon, Logo, Pills, STATE_ICONS, Switch, type IconName } from "./parts";
import type { AiLink } from "./useAi";
import type { Panel } from "./usePanel";

const GB = 1024 ** 3;

interface AppearanceProps {
  sensors: Sensors;
  settings: Settings;
  shade: "claro" | "escuro";
  change: (part: Partial<Settings>) => void;
}

type Section = "aparencia" | "teclado" | "alertas" | "painel" | "conectar";
const SECTIONS: [Section & IconName, string][] = [
  ["aparencia", "Aparência"],
  ["teclado", "Atalhos"],
  ["alertas", "Alertas"],
  ["painel", "Overlay"],
  ["conectar", "Conectar IA"],
];

export function SettingsPage(props: AppearanceProps & { panel: Panel; ai: AiLink }) {
  const { panel, ai, ...appearance } = props;
  const [section, setSection] = useState<Section>("aparencia");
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
        {section === "alertas" && <Alerts />}
        {section === "painel" && <PanelSettings panel={panel} />}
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
      <SavedSwitch
        name="autostart"
        usual={false}
        title="Abrir junto com o Windows"
        note="Inicia minimizado, ao lado do relógio"
      />
    </>
  );
}

function Alerts() {
  return (
    <>
      <header>
        <h1>Alertas</h1>
      </header>
      <SavedSwitch
        name="game_alert"
        usual
        title="Resumo depois do jogo"
        note="Um aviso do Windows, sem som, com o FPS e as temperaturas da partida"
      />
    </>
  );
}

function SavedSwitch(props: {
  name: "autostart" | "game_alert";
  usual: boolean;
  title: string;
  note: string;
}) {
  const { on, problem, choose } = useSavedSwitch(props.name, props.usual);
  return (
    <label className="option">
      <span>
        {props.title}
        <small role={problem ? "alert" : undefined}>
          {problem ? "Não consegui guardar a escolha. Tente de novo." : props.note}
        </small>
      </span>
      <Switch checked={on ?? props.usual} disabled={on == null && !problem} onChange={choose} />
    </label>
  );
}

/** Só aparece em PC com mais de uma placa. */
function MainGpu({ gpus }: { gpus: { id: string; name: string }[] }) {
  const { id, problem, choose } = useMainGpu();
  if (gpus.length < 2) return null;
  // A escolhida vem na frente. Aqui a ordem não muda enquanto a pessoa escolhe.
  const cards = [...gpus].sort((a, b) => (a.id < b.id ? -1 : 1));
  const names = gpuNames(cards);
  return (
    <label className="option main-gpu">
      <span>
        Placa de vídeo principal
        <small role={problem ? "alert" : undefined}>
          {problem ? "Não consegui guardar a escolha. Tente de novo." : "A que aparece no início e no overlay"}
        </small>
      </span>
      <select
        value={cards.some((card) => card.id === id) ? id! : ""}
        onChange={(event) => choose(event.target.value || null)}
      >
        <option value="">Automática</option>
        {cards.map((card, index) => (
          <option key={card.id} value={card.id}>
            {names[index]}
          </option>
        ))}
      </select>
    </label>
  );
}

export function ThisPc(props: { sensors: Sensors; fahrenheit: boolean; openSensors: () => void }) {
  const { sensors, fahrenheit, openSensors } = props;
  const { info, failed } = useSystemInfo();
  const join = (...parts: (string | number | null | undefined)[]) =>
    parts.filter((part) => part != null && part !== "").join(" ") || "—";
  const size = (bytes: number | null) => (bytes == null ? null : `${Math.round(bytes / GB)} GB`);

  const slow = slowMemory(info?.memory_modules ?? []);
  const groups: [string, [string, string][]][] = info
    ? [
        [
          "Processador",
          [
            ["Modelo", join(info.cpu.name)],
            ["Núcleos", join(info.cpu.cores)],
            ["Threads", join(info.cpu.threads)],
            ["Soquete", join(info.cpu.socket)],
            ...(info.cpu.vendor === "GenuineIntel"
              ? [["Leitura", "Ainda não testada num processador Intel real"] as [string, string]]
              : []),
          ],
        ],
        ...info.gpus.map((gpu): [string, [string, string][]] => {
          const note = untested(gpu.vendor);
          return [
            gpu.integrated ? "Placa de vídeo do processador" : "Placa de vídeo",
            [
              ["Modelo", join(gpu.name)],
              ["Memória", gpu.integrated ? "Usa a memória do PC" : join(size(gpu.vram_bytes))],
              ["Driver", join(gpu.driver)],
              ...(note ? [["Leitura", note] as [string, string]] : []),
            ],
          ];
        }),
        [
          "Placa-mãe",
          [
            ["Fabricante", join(info.board?.manufacturer)],
            ["Modelo", join(info.board?.product)],
            ["BIOS", join(info.bios?.version)],
            ["Windows", join(info.os)],
            ...boardFacts(sensors.failed ? null : sensors.data),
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
        ...info.disks.map((disk): [string, [string, string][]] => [
          "Disco",
          [
            ["Modelo", join(disk.model)],
            ["Tipo", join(disk.bus, disk.kind)],
            ...diskFacts(sensors.failed ? null : sensors.data, disk.number, fahrenheit),
          ],
        ]),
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
      {slow && (
        <p className="notice">
          <Icon name="atencao" />
          <span>
            Sua memória RAM está a {slow.now} MT/s, mas os pentes anunciam {slow.rated} MT/s. Isso se liga na BIOS, no
            perfil XMP ou EXPO, se o processador e a placa-mãe aceitarem. O Coolhead não mexe na BIOS.
          </span>
        </p>
      )}
      <MainGpu gpus={sensors.data?.gpus ?? []} />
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
