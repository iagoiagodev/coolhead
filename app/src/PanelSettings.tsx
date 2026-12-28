import { useState, type CSSProperties } from "react";
import {
  gameNotice,
  hotkeyNames,
  noFps,
  notice,
  POSITIONS,
  STYLES,
  windowNotice,
  withMetric,
  type Metric,
  type OpenWindow,
  type PanelInfo,
  type PanelStyle,
} from "./panel";
import { PanelPreview } from "./PanelPreview";
import { Icon, Pills, Switch } from "./parts";
import { useOpenWindows, usePanelGames, type Panel } from "./usePanel";

const DRAWINGS: Record<PanelStyle, { box?: [number, number, number, number, number]; line: string }> = {
  line: { box: [4, 22, 80, 20, 7], line: "M13 32H25M34 32H40M48 32H54M63 32H75" },
  compact: {
    box: [15, 4, 58, 56, 9],
    line: "M25 15H39M47 17L52 11 57 17 63 15M25 27H31M41 27H47M57 27H63M25 39H63M25 50H63",
  },
  text: {
    line: "M27 12H47M27 24H39M53 24H61M27 34H39M53 34H61M27 44H39M53 44H61M27 54H39M53 54H61",
  },
  full: {
    box: [12, 1, 64, 62, 9],
    line: "M21 10H39M21 24L29 21 37 24 47 15 53 24 67 22M21 36H31M39 36H49M57 36H67M21 46H67M21 55H67",
  },
  bar: {
    box: [1, 18, 86, 28, 8],
    line: "M9 32H21M29 34L35 32 40 26 45 34M53 28H60M53 36H60M69 28H79M69 36H79",
  },
};
const COLORS = [
  { name: "Coral", color: "#ff7f5c" },
  { name: "Branco", color: "#f4f6f7" },
  { name: "Roxo", color: "#a594ff" },
  { name: "Verde", color: "#7fe0a8" },
  { name: "Azul", color: "#7cc4ff" },
];
/** Abaixo disso um jogo claro passa pelo fundo e o overlay parece cinza. */
const MIN_OPACITY = 80;
const TABS = [
  ["visual", "Visual"],
  ["itens", "Itens"],
  ["jogos", "Jogos"],
] as const;

export type PanelTab = (typeof TABS)[number][0];

export function PanelSettings({ panel, start = "visual" }: { panel: Panel; start?: PanelTab }) {
  const [tab, setTab] = useState(start);
  const { info } = panel;
  if (!info) return <h1>Overlay</h1>;
  const { config } = info;
  const line = notice(info.status);
  const reason = line.tone === "ok" && noFps(info.window);
  return (
    <>
      <header>
        <div>
          <h1>Overlay</h1>
          <p className={`notice ${line.tone ?? ""}`} role="status">
            {line.icon && <Icon name={line.icon} />}
            {line.text}
            {reason && `. ${reason}`}
          </p>
        </div>
        <div className="actions">
          {info.status.situation === "failed" && (
            <button type="button" className="button" onClick={() => void panel.retry()}>
              <Icon name="reiniciar" size={18} />
              Tentar de novo
            </button>
          )}
          <label>
            Mostrar o overlay
            <Switch checked={info.on} onChange={(on) => void panel.setOn(on)} />
          </label>
        </div>
      </header>
      <div className="panel-columns">
        <div className="panel-preview">
          <PanelPreview view={info.view} config={config} />
          <fieldset className="styles" aria-label="Estilo">
            {STYLES.map(({ id, name, level }) => {
              const { box, line } = DRAWINGS[id];
              return (
                <label key={id}>
                  <input
                    type="radio"
                    name="estilo"
                    className="hidden"
                    checked={config.style === id}
                    onChange={() => panel.configure({ style: id })}
                  />
                  <span className="drawing">
                    <svg viewBox="0 0 88 64" aria-hidden="true">
                      {box && <rect x={box[0]} y={box[1]} width={box[2]} height={box[3]} rx={box[4]} />}
                      <path d={line} />
                    </svg>
                  </span>
                  {name}
                  <small>{level}</small>
                </label>
              );
            })}
          </fieldset>
          <Reset panel={panel} info={info} />
        </div>
        <section className="panel-custom">
          <Pills label="Personalizar" options={TABS} value={tab} onChange={setTab} />
          {tab === "visual" && <Visual panel={panel} info={info} />}
          {tab === "itens" && <Items panel={panel} info={info} />}
          {tab === "jogos" && <Games panel={panel} info={info} />}
        </section>
      </div>
    </>
  );
}

interface Props {
  panel: Panel;
  info: PanelInfo;
}

function Reset({ panel, info }: Props) {
  const seconds = info.reset_seconds;
  const inGame = info.status.path != null && ["off", "opening", "showing"].includes(info.status.situation);
  const hotkey = info.hotkeys.find(({ action }) => action === "reset_stats")?.hotkey;
  return (
    <div className="reset">
      <p>
        {seconds == null
          ? "Zerar média, 1% e 0,1% low"
          : seconds === 0
            ? "Zerado agora"
            : `Zerado há ${seconds} s`}
        <small>
          {seconds != null
            ? "O 0,1% low volta depois de 1.000 quadros"
            : hotkey
              ? `No jogo: ${hotkeyNames(hotkey).join(" + ")}`
              : "As contas do jogo recomeçam"}
        </small>
      </p>
      <button
        type="button"
        className="button"
        disabled={!inGame}
        title={inGame ? undefined : "Funciona com o overlay em um jogo"}
        onClick={() => void panel.resetStats()}
      >
        <Icon name="reiniciar" size={18} />
        Zerar
      </button>
    </div>
  );
}

const SIZES = [
  ["85", "Pequeno"],
  ["100", "Médio"],
  ["130", "Grande"],
] as const;

function Visual({ panel, info }: Props) {
  const { config } = info;
  const plain = config.style === "text";
  const color = COLORS.find((item) => item.color === config.accent.toLowerCase());
  return (
    <div className="visual">
      <div className="position">
        <p>
          Posição
          <small>{POSITIONS.find(({ id }) => id === config.position)?.name}</small>
        </p>
        <fieldset aria-label="Posição">
          {POSITIONS.map(({ id, name }) => (
            <input
              key={id}
              type="radio"
              name="posicao"
              aria-label={name}
              title={name}
              checked={config.position === id}
              onChange={() => panel.configure({ position: id })}
            />
          ))}
        </fieldset>
      </div>
      <div>
        <p>Tamanho</p>
        <Pills
          label="Tamanho"
          options={SIZES}
          value={String(config.scale_pct) as (typeof SIZES)[number][0]}
          onChange={(scale) => panel.configure({ scale_pct: Number(scale) })}
        />
      </div>
      <label>
        <p>
          Opacidade do fundo
          <b>{plain ? "Sem fundo" : `${config.opacity_pct}%`}</b>
        </p>
        <input
          type="range"
          min={MIN_OPACITY}
          max={100}
          disabled={plain}
          value={plain ? MIN_OPACITY : config.opacity_pct}
          style={
            {
              "--valor": `${plain ? 0 : ((config.opacity_pct - MIN_OPACITY) * 100) / (100 - MIN_OPACITY)}%`,
            } as CSSProperties
          }
          onChange={(event) => panel.configure({ opacity_pct: Number(event.target.value) })}
        />
        <small className="ends">
          <span>{MIN_OPACITY}%</span>
          <span>100%</span>
        </small>
      </label>
      <div>
        <p>
          Cor do FPS e do gráfico
          <span>{color?.name ?? "Outra cor"}</span>
        </p>
        <fieldset className="colors" aria-label="Cor do FPS e do gráfico">
          {COLORS.map((item) => (
            <input
              key={item.name}
              type="radio"
              name="cor"
              aria-label={item.name}
              title={item.name}
              checked={item === color}
              style={{ "--cor": item.color } as CSSProperties}
              onChange={() => panel.configure({ accent: item.color })}
            />
          ))}
          <label className={color ? "" : "chosen"} title="Outra cor">
            <Icon name="mais" />
            <input
              type="color"
              aria-label="Outra cor"
              value={config.accent}
              onChange={(event) => panel.configure({ accent: event.target.value })}
            />
          </label>
        </fieldset>
      </div>
      <label className="item">
        Mostrar marca
        <Switch checked={config.mark} onChange={(mark) => panel.configure({ mark })} />
      </label>
      <button type="button" className="button" onClick={() => void panel.resetConfig()}>
        Voltar o visual ao padrão
      </button>
    </div>
  );
}

const FLOW: [Metric, string][] = [
  ["fps", "FPS atual"],
  ["average", "Média"],
  ["low_1", "1% low"],
  ["low_01", "0,1% low"],
  ["frame_time", "Tempo por quadro e gráfico"],
];
const COLUMNS = [
  ["temperature", "Temp."],
  ["usage", "Uso"],
  ["clock", "Clock"],
  ["power", "Watts"],
] as const;
const MEMORIES: [Metric, string][] = [
  ["vram", "Memória da placa (VRAM)"],
  ["memory", "Memória RAM"],
];

function Items({ panel, info }: Props) {
  const { config } = info;
  const change = (metric: Metric, on: boolean) => panel.configure(withMetric(config, metric, on));
  const shown = (metric: Metric) => config.items[config.style].includes(metric);
  const switches = (list: [Metric, string][]) =>
    list.map(([metric, name]) => (
      <label key={metric} className="item">
        {name}
        <Switch checked={shown(metric)} onChange={(on) => change(metric, on)} />
      </label>
    ));
  return (
    <div className="items">
      {switches(FLOW)}
      <table>
        <thead>
          <tr>
            <td />
            {COLUMNS.map(([id, name]) => (
              <th key={id} scope="col">
                {name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {(["cpu", "gpu"] as const).map((part) => (
            <tr key={part}>
              <th scope="row">{part.toUpperCase()}</th>
              {COLUMNS.map(([id, name]) => (
                <td key={id}>
                  <input
                    type="checkbox"
                    aria-label={`${part.toUpperCase()}: ${name}`}
                    checked={shown(`${part}_${id}`)}
                    onChange={(event) => change(`${part}_${id}`, event.target.checked)}
                  />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {switches(MEMORIES)}
      <small>Cada estilo guarda a sua própria lista</small>
    </div>
  );
}

function Games({ panel, info }: Props) {
  const { games, failed, turn } = usePanelGames();
  const [all, setAll] = useState(false);
  const [choosing, setChoosing] = useState(false);
  if (choosing) return <Windows panel={panel} info={info} onClose={() => setChoosing(false)} />;
  // O jogo que só aceita o overlay por cima já está na lista.
  const window = info.window?.from_game ? null : info.window;
  const chosen = window && windowNotice(window, info.on);
  const shown = games?.filter((game) => all || game.game || game.on);
  return (
    <div className="games">
      <ul>
        {chosen && (
          <li>
            <label>
              <span>
                {window.name}
                <small className={`notice ${chosen.tone ?? ""}`}>
                  {chosen.icon && <Icon name={chosen.icon} size={18} />}
                  {chosen.text}
                </small>
              </span>
              <Switch checked onChange={() => void panel.pickWindow(null)} />
            </label>
          </li>
        )}
        {shown?.map((game) => {
          const line = gameNotice(game, info.status, info.window);
          return (
            <li key={game.path}>
              <label title={game.path}>
                <span>
                  {game.name}
                  <small className={`notice ${line.tone ?? ""}`}>
                    {line.icon && <Icon name={line.icon} size={18} />}
                    {line.text}
                  </small>
                </span>
                <Switch
                  checked={game.on}
                  disabled={game.protected && !game.on}
                  onChange={(on) => {
                    turn(game.path, on);
                    void panel.setGame(game, on);
                  }}
                />
              </label>
            </li>
          );
        })}
      </ul>
      {!shown?.length && !chosen && (
        <p className="none">
          {failed
            ? "Não consegui ver os programas abertos."
            : games
              ? "Abra um jogo e ele aparece aqui."
              : "Procurando jogos abertos..."}
        </p>
      )}
      {games?.some((game) => !game.game && !game.on) && (
        <button type="button" className="link" aria-expanded={all} onClick={() => setAll(!all)}>
          {all ? "Mostrar só jogos" : "Meu jogo não está na lista"}
        </button>
      )}
      <button type="button" className="button choose" onClick={() => setChoosing(true)}>
        <Icon name="app" size={18} />
        {window ? "Trocar janela" : "Escolher janela"}
      </button>
      <p className="warning">
        <Icon name="atencao" />
        Jogo online com anti-cheat pode bloquear o overlay ou punir sua conta. Nesses jogos, deixe o
        overlay desligado.
      </p>
    </div>
  );
}

function Windows({ panel, info, onClose }: Props & { onClose: () => void }) {
  const { list, failed } = useOpenWindows();
  const [gone, setGone] = useState(false);
  const hotkey = info.hotkeys.find(({ action }) => action === "pick_window")?.hotkey;
  const pick = async (window: OpenWindow) => {
    const found = await panel.pickWindow(window).catch(() => false);
    if (found) onClose();
    else setGone(true);
  };
  return (
    <div className="windows">
      <button type="button" className="back" onClick={onClose}>
        <Icon name="voltar" />
        Escolher janela
      </button>
      {hotkey && (
        <p className="focused">
          <Icon name="teclado" size={22} />
          <span>
            Usar a janela em foco
            <small>No app, aperte {hotkeyNames(hotkey).join(" + ")}</small>
          </span>
        </p>
      )}
      <h2>Janelas abertas</h2>
      {gone && <p role="alert">Essa janela já fechou. Escolha outra.</p>}
      <ul>
        {list?.map((window) => (
          <li key={window.id}>
            <button type="button" disabled={window.protected} onClick={() => void pick(window)}>
              <i>
                <Icon name={window.game ? "jogos" : "app"} size={18} />
              </i>
              <span>
                {window.name}
                {window.protected ? (
                  <small className="notice atencao">
                    <Icon name="escudo" size={16} />
                    Tem anti-cheat
                  </small>
                ) : (
                  <small>{window.title}</small>
                )}
              </span>
              <b>{window.chosen ? "Em uso" : "Usar"}</b>
            </button>
          </li>
        ))}
      </ul>
      {!list?.length && (
        <p className="none">
          {failed
            ? "Não consegui ver as janelas abertas."
            : list
              ? "Abra um app e ele aparece aqui."
              : "Procurando janelas abertas..."}
        </p>
      )}
    </div>
  );
}
