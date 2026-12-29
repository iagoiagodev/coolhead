import { useEffect, useState } from "react";
import {
  hotkeyNames,
  pressedHotkey,
  type Hotkey,
  type HotkeyAction,
  type HotkeyState,
  type PanelInfo,
} from "./panel";
import { Icon, Switch, type IconName } from "./parts";
import type { Panel } from "./usePanel";

const ACTIONS: Record<HotkeyAction, { icon: IconName; name: string; use: string; help?: string }> = {
  toggle_panel: {
    icon: "painel",
    name: "Mostrar ou esconder o overlay",
    use: "mostrar ou esconder o overlay",
  },
  panel_style: {
    icon: "trocar",
    name: "Trocar o estilo do overlay",
    use: "trocar o estilo do overlay",
  },
  pick_window: {
    icon: "app",
    name: "Usar o overlay na janela em foco",
    use: "usar o overlay na janela em foco",
    help: "De novo na mesma janela, esconde ou mostra. Vale também fora de jogo",
  },
  reset_stats: {
    icon: "reiniciar",
    name: "Zerar média, 1% low e 0,1% low",
    use: "zerar a média, o 1% low e o 0,1% low",
  },
  toggle_recording: {
    icon: "gravar",
    name: "Começar ou parar a gravação",
    use: "começar ou parar a gravação",
    help: "O resultado fica na tela Jogos",
  },
  mark: {
    icon: "marcar",
    name: "Marcar um momento no gráfico",
    use: "marcar um momento",
    help: "Só vale durante uma gravação",
  },
  save_numbers: {
    icon: "foto",
    name: "Tirar print dos números",
    use: "tirar print dos números",
    help: "Guarda os números, não a tela do jogo. Fica em Imagens, na pasta Coolhead",
  },
};

interface Refused {
  action: HotkeyAction;
  hotkey: Hotkey;
  state: HotkeyState;
}

/** O que acontece com as teclas sem jogo aberto. */
function outside({ hotkeys }: PanelInfo): string {
  const kept = hotkeys.find(({ action }) => action === "pick_window")?.hotkey;
  if (!kept) return "Fora do jogo, as teclas ficam livres para os outros programas";
  return `Fora do jogo, só o ${hotkeyNames(kept).join(" + ")} continua ligado`;
}

export function HotkeySettings({ panel }: { panel: Panel }) {
  const [listening, setListening] = useState<HotkeyAction | null>(null);
  const [refused, setRefused] = useState<Refused | null>(null);
  const [failed, setFailed] = useState(false);
  const { info, capture, setHotkey } = panel;

  const listen = (action: HotkeyAction) => {
    setRefused(null);
    setFailed(false);
    setListening(action);
  };
  const choose = async (action: HotkeyAction, hotkey: Hotkey, replace: boolean) => {
    setListening(null);
    setRefused(null);
    try {
      const state = await setHotkey(action, hotkey, replace);
      if (state !== "active") setRefused({ action, hotkey, state });
    } catch {
      setFailed(true);
      void capture(false);
    }
  };

  useEffect(() => {
    if (!listening) return;
    // As teclas em uso precisam ficar livres para chegar até aqui.
    void capture(true);
    let chosen = false;
    const cancel = () => setListening(null);
    const press = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.keyCode === 27) return cancel();
      const hotkey = pressedHotkey(event);
      if (!hotkey || event.repeat) return;
      chosen = true;
      void choose(listening, hotkey, false);
    };
    window.addEventListener("keydown", press, true);
    window.addEventListener("blur", cancel);
    return () => {
      window.removeEventListener("keydown", press, true);
      window.removeEventListener("blur", cancel);
      if (!chosen) void capture(false);
    };
  }, [listening]);

  return (
    <>
      <header>
        <div>
          <h1>Atalhos</h1>
          <p className="notice">Clique nas teclas para trocar. Funcionam dentro do jogo.</p>
        </div>
        <button
          type="button"
          className="button"
          onClick={() => {
            setListening(null);
            setRefused(null);
            void panel.resetHotkeys().catch(() => setFailed(true));
          }}
        >
          Voltar ao padrão
        </button>
      </header>
      <ul className="hotkeys">
        {info?.hotkeys.map((saved) => {
          const { action } = saved;
          const { icon, name, help } = ACTIONS[action];
          const wrong = refused?.action === action ? refused : null;
          const hotkey = wrong?.hotkey ?? saved.hotkey;
          const state = wrong?.state ?? saved.state;
          const problem = hotkey && state && state !== "active" ? state : null;
          return (
            <li key={action} className={problem ? "problem" : ""}>
              <div>
                <Icon name={icon} size={24} />
                <span>
                  {name}
                  {help && <small>{help}</small>}
                </span>
                {listening === action ? (
                  <button type="button" className="listening" onClick={() => setListening(null)}>
                    Aperte as teclas agora
                    <small>Esc cancela</small>
                  </button>
                ) : (
                  <button
                    type="button"
                    className="keys"
                    aria-label={`${name}: ${hotkey ? hotkeyNames(hotkey).join(" + ") : "sem atalho"}. Trocar`}
                    onClick={() => listen(action)}
                  >
                    {(hotkey ? hotkeyNames(hotkey) : ["Escolher teclas"]).map((key) => (
                      <kbd key={key}>{key}</kbd>
                    ))}
                  </button>
                )}
              </div>
              {problem && listening !== action && (
                <div role="alert">
                  <Icon name="atencao" />
                  <span>
                    {typeof problem === "object"
                      ? `Já serve para ${ACTIONS[problem.repeated].use}`
                      : problem === "taken"
                        ? "Já usada por outro programa"
                        : "O Windows não deixa usar essas teclas. Junte Ctrl ou Alt com outra tecla"}
                  </span>
                  {typeof problem === "object" && hotkey && (
                    <button
                      type="button"
                      className="button"
                      onClick={() => void choose(action, hotkey, true)}
                    >
                      Usar aqui
                    </button>
                  )}
                  <button type="button" className="button main" onClick={() => listen(action)}>
                    Escolher outra
                  </button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {info && (
        <label className="option">
          <span>
            Só com um jogo aberto
            <small>{outside(info)}</small>
          </span>
          <Switch
            checked={info.hotkeys_in_game}
            onChange={(on) => void panel.setHotkeysInGame(on).catch(() => setFailed(true))}
          />
        </label>
      )}
      {failed && <p role="alert">Não consegui trocar o atalho. Feche e abra o Coolhead.</p>}
    </>
  );
}
