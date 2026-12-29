import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { Advanced } from "./Advanced";
import type { AiPlan } from "./ai";
import { AiPlanDialog } from "./AiPlanDialog";
import { AiRequestDialog } from "./ConnectAi";
import { useSensors, useSettings, type Level, type Sensors } from "./hooks";
import { SettingsPage, ThisPc } from "./Pages";
import { GamesPage } from "./Games";
import { HistoryPage } from "./HistoryPage";
import { clock } from "./played";
import { NewsCard, useNews } from "./News";
import { capital, PART_NAMES, remaining, TESTING } from "./bench";
import { format, partStatus } from "./logic";
import { Icon, Mark, Pills, type IconName } from "./parts";
import { ServiceCard, useOldService } from "./Service";
import { Inviting } from "./TurnOn";
import { Simple } from "./Simple";
import { TestsPage } from "./Tests";
import { TweaksPage } from "./TweaksPage";
import { useBench, type Bench } from "./useBench";
import { Welcome } from "./Welcome";
import { UpdateButton, useUpdate } from "./Update";
import { useAi } from "./useAi";
import { usePanel } from "./usePanel";
import { useSessions, type SessionList } from "./useSessions";

const KNOWN_KEY = "coolhead-abertura";
/** Cinco cliques na marca, cada um perto do outro. */
const CLICKS = 5;
const CLICK_GAP_MS = 700;
const TREAT_MS = 3000;

const firstTime = () =>
  isTauri()
    ? !localStorage.getItem(KNOWN_KEY)
    : new URLSearchParams(location.search).has("abertura");

/** Conta os cliques na marca. Devolve se é hora de mostrar as leituras do dia. */
function useTreat() {
  const clicks = useRef({ count: 0, at: 0 });
  const [treat, setTreat] = useState(false);
  useEffect(() => {
    if (!treat) return;
    const timer = setTimeout(() => setTreat(false), TREAT_MS);
    return () => clearTimeout(timer);
  }, [treat]);
  const click = () => {
    const now = Date.now();
    const count = now - clicks.current.at < CLICK_GAP_MS ? clicks.current.count + 1 : 1;
    clicks.current = { count, at: now };
    if (count === CLICKS) setTreat(true);
  };
  return [treat, click] as const;
}

type Page = "inicio" | "jogos" | "testes" | "otimizar" | "pc" | "historico" | "ajustes";
/** Só telas que já funcionam. */
const MENU: [Page & IconName, string][] = [
  ["inicio", "Início"],
  ["jogos", "Jogos"],
  ["testes", "Testes"],
  ["otimizar", "Otimizações"],
  ["pc", "Meu PC"],
  ["historico", "Histórico"],
  ["ajustes", "Ajustes"],
];
const LEVELS: [Level, string][] = [
  ["simples", "Simples"],
  ["avancado", "Avançado"],
];

function WindowButtons() {
  if (!isTauri()) return null;
  const window = getCurrentWindow();
  const buttons: [string, string, () => Promise<void>][] = [
    ["Minimizar", "M1 6h10", () => window.minimize()],
    ["Maximizar", "M1.5 1.5h9v9h-9Z", () => window.toggleMaximize()],
    ["Fechar", "M1.5 1.5l9 9M10.5 1.5l-9 9", () => window.close()],
  ];
  return (
    <div className="window">
      {buttons.map(([name, path, act]) => (
        <button key={name} type="button" aria-label={name} title={name} onClick={() => void act()}>
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <path d={path} />
          </svg>
        </button>
      ))}
    </div>
  );
}

/** O que a marca do topo conta agora. Peça quente vem primeiro, depois gravação e teste. */
function markNews(
  { data, points, failed }: Sensors,
  bench: Bench,
  sessions: SessionList,
  fahrenheit: boolean,
) {
  const hot = (["cpu", "gpu"] as const).find(
    (part) => partStatus(part, data, points, failed).state === "quente",
  );
  if (hot) {
    const now = format(points.at(-1)![`${hot}Temp`], "temp", fahrenheit);
    return { state: "quente", text: `${PART_NAMES[hot]} em ${now}.` } as const;
  }
  const recording = sessions.info?.now.recording;
  if (recording) {
    const text = `Gravando ${recording.game}. ${clock(recording.elapsed_s)}.`;
    return { state: "gravando", text } as const;
  }
  const run = bench.info?.view.run;
  if (!run) return null;
  const left = capital(remaining(run.total_s - run.elapsed_s));
  return { state: "testando", text: `${TESTING[run.queue[run.current].part]}. ${left}.` } as const;
}

export function App() {
  const sensors = useSensors();
  const { settings, shade, change } = useSettings();
  const panel = usePanel(settings.fahrenheit);
  const update = useUpdate();
  const ai = useAi();
  /** O plano que está sendo aplicado sai da lista de pedidos, mas continua na tela. */
  const [held, setHeld] = useState<AiPlan | null>(null);
  const request = held ?? ai.info?.request;
  const [page, setPage] = useState<Page>("inicio");
  const bench = useBench(page === "testes");
  const sessions = useSessions();
  const news = markNews(sensors, bench, sessions, settings.fahrenheit);
  const [welcome, setWelcome] = useState(firstTime);
  const whatsNew = useNews(update.current, welcome);
  const service = useOldService(update.current);
  const invited =
    service.old && !whatsNew.items && !welcome && !request && news?.state !== "quente";
  const recordKey = panel.info?.hotkeys.find(({ action }) => action === "toggle_recording");
  const [treat, clickMark] = useTreat();
  /** Nunca por cima de um alerta. */
  const showTreat = treat && news?.state !== "quente";
  const readings = (sensors.today?.readings ?? 0).toLocaleString("pt-BR");
  const note = showTreat ? `Leituras de hoje: ${readings}` : news?.text;
  // O clique no aviso do Windows, depois do jogo.
  useEffect(() => {
    if (!isTauri()) return;
    const listener = listen("open-games", () => setPage("jogos"));
    return () => void listener.then((stop) => stop());
  }, []);
  const closeWelcome = () => {
    localStorage.setItem(KNOWN_KEY, "1");
    const close = () => flushSync(() => setWelcome(false));
    // A Cunha grande sobe e vira a marca do topo.
    if (document.documentElement.dataset.movimento === "sim") document.startViewTransition(close);
    else close();
  };
  const openSensors = () => {
    change({ level: "avancado" });
    setPage("inicio");
  };

  return (
    <>
      <header className="top" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <span className={showTreat ? "news treat" : "news"} onClick={clickMark}>
            <Mark state={news?.state} />
            {note && <span className="bubble">{note}</span>}
          </span>
          <span data-tauri-drag-region>Coolhead</span>
          {update.current && <small data-tauri-drag-region>{update.current}</small>}
          <UpdateButton {...update} />
        </div>
        {!welcome && (
          <nav>
            {MENU.map(([id, name]) => (
              <button
                key={id}
                type="button"
                aria-current={page === id ? "page" : undefined}
                aria-label={name}
                title={name}
                onClick={() => setPage(id)}
              >
                <Icon name={id} size={18} />
                <span>{name}</span>
              </button>
            ))}
          </nav>
        )}
        {!welcome && (
          <Pills
            label="Simples ou avançado"
            options={LEVELS}
            value={settings.level}
            onChange={(level) => {
              change({ level });
              setPage("inicio");
            }}
          />
        )}
        <WindowButtons />
      </header>
      {update.problem && (
        <p className="update-problem" role="alert">
          {update.problem}
        </p>
      )}
      {!welcome && (
        <Inviting.Provider value={invited}>
          <main>
            {page === "inicio" &&
              (settings.level === "simples" ? (
                <Simple sensors={sensors} fahrenheit={settings.fahrenheit} openSensors={openSensors} />
              ) : (
                <Advanced sensors={sensors} fahrenheit={settings.fahrenheit} />
              ))}
            {page === "jogos" && (
              <GamesPage
                sessions={sessions}
                fahrenheit={settings.fahrenheit}
                hotkey={recordKey?.state === "active" ? recordKey.hotkey : null}
              />
            )}
            {page === "testes" && (
              <TestsPage bench={bench} sensors={sensors} fahrenheit={settings.fahrenheit} />
            )}
            {page === "otimizar" && (
              <TweaksPage
                sessions={sessions}
                hotkey={recordKey?.state === "active" ? recordKey.hotkey : null}
              />
            )}
            {page === "pc" && (
              <ThisPc sensors={sensors} fahrenheit={settings.fahrenheit} openSensors={openSensors} />
            )}
            {page === "historico" && (
              <HistoryPage sensors={sensors} sessions={sessions} fahrenheit={settings.fahrenheit} />
            )}
            {page === "ajustes" && (
              <SettingsPage
                sensors={sensors}
                settings={settings}
                shade={shade}
                change={change}
                panel={panel}
                ai={ai}
              />
            )}
          </main>
        </Inviting.Provider>
      )}
      {welcome && <Welcome sensors={sensors} close={closeWelcome} />}
      {whatsNew.items && !welcome && !request && news?.state !== "quente" && (
        <NewsCard version={update.current} items={whatsNew.items} close={whatsNew.close} />
      )}
      {invited && <ServiceCard close={service.close} />}
      {request?.ask === "plan" && (
        <AiPlanDialog
          key={request.id}
          ai={ai}
          plan={request}
          hold={(on) => setHeld(on ? request : null)}
          applied={() => {
            setHeld(null);
            if (welcome) closeWelcome();
            setPage("otimizar");
            // Se a tela já estava aberta, ela lê os ajustes de novo quando a janela volta.
            window.dispatchEvent(new Event("focus"));
          }}
        />
      )}
      {request?.ask === "test" && (
        <AiRequestDialog
          key={request.id}
          ai={ai}
          request={request}
          blind={request.parts.includes("cpu") && sensors.data?.cpu.temperature_c == null}
          allowed={() => {
            if (welcome) closeWelcome();
            setPage("testes");
          }}
        />
      )}
    </>
  );
}
