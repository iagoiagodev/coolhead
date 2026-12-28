import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useState } from "react";
import { Advanced } from "./Advanced";
import { AiRequestDialog } from "./ConnectAi";
import { useSensors, useSettings, type Level } from "./hooks";
import { SettingsPage, ThisPc } from "./Pages";
import { Icon, Mark, Pills, type IconName } from "./parts";
import { Simple } from "./Simple";
import { TestsPage } from "./Tests";
import { UpdateButton, useUpdate } from "./Update";
import { useAi } from "./useAi";
import { usePanel } from "./usePanel";

type Page = "inicio" | "testes" | "pc" | "ajustes";
/** Só telas que já funcionam. */
const MENU: [Page & IconName, string][] = [
  ["inicio", "Início"],
  ["testes", "Testes"],
  ["pc", "Meu PC"],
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

export function App() {
  const sensors = useSensors();
  const { settings, shade, change } = useSettings();
  const panel = usePanel(settings.fahrenheit);
  const update = useUpdate();
  const ai = useAi();
  const request = ai.info?.request;
  const [page, setPage] = useState<Page>("inicio");
  const View = settings.level === "simples" ? Simple : Advanced;

  return (
    <>
      <header className="top" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <Mark />
          <span data-tauri-drag-region>Coolhead</span>
          {update.current && <small data-tauri-drag-region>{update.current}</small>}
          <UpdateButton {...update} />
        </div>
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
        <Pills
          label="Simples ou avançado"
          options={LEVELS}
          value={settings.level}
          onChange={(level) => {
            change({ level });
            setPage("inicio");
          }}
        />
        <WindowButtons />
      </header>
      {update.problem && (
        <p className="update-problem" role="alert">
          {update.problem}
        </p>
      )}
      <main>
        {page === "inicio" && <View sensors={sensors} fahrenheit={settings.fahrenheit} />}
        {page === "testes" && <TestsPage sensors={sensors} fahrenheit={settings.fahrenheit} />}
        {page === "pc" && <ThisPc />}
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
      {request && (
        <AiRequestDialog
          key={request.id}
          ai={ai}
          request={request}
          blind={request.parts.includes("cpu") && sensors.data?.cpu.temperature_c == null}
          allowed={() => setPage("testes")}
        />
      )}
    </>
  );
}
