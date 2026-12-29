import { useEffect, useRef, useState } from "react";
import { LIMITS, limitOf, recordNote, type Exe, type GameOptions } from "./myGames";
import { Icon, Pills, Switch } from "./parts";
import { useGameOptions } from "./useMyGames";

/** Os ajustes de um jogo. Cada mudança vale na hora. */
export function GameDialog(props: { game: Exe; close: () => void; notGame: () => void }) {
  const { game, close, notGame } = props;
  const dialog = useRef<HTMLDialogElement>(null);
  const { options: saved, problem, set } = useGameOptions(game);
  const [changed, setChanged] = useState<GameOptions | null>(null);
  /** Uma mudança por vez, na ordem dos cliques. */
  const queue = useRef(Promise.resolve<unknown>(undefined));
  useEffect(() => dialog.current?.showModal(), []);
  // O que não deu para guardar volta a aparecer como está.
  const options = problem ? saved : (changed ?? saved);
  const blocked = saved?.protected ?? false;

  const change = (part: Partial<GameOptions>) => {
    if (!options) return;
    const { on, record, limit_s, warn_hot } = { ...options, ...part };
    const next = { on, record, limit_s, warn_hot };
    setChanged(next);
    queue.current = queue.current.then(() => set(next));
  };
  return (
    <dialog ref={dialog} className="heavy sure game-dialog" aria-labelledby="ajustes-do-jogo" onClose={close}>
      <div>
        <h2 id="ajustes-do-jogo">{game.name}</h2>
        <p title={game.path}>{game.path}</p>
      </div>
      {options && (
        <div className="game-options">
          <label>
            <span>
              Overlay neste jogo
              <small>
                {blocked ? "Tem anti-cheat. O overlay não liga nele" : "Não apareceu? Use janela sem borda"}
              </small>
            </span>
            <Switch checked={options.on} disabled={blocked && !options.on} onChange={(on) => change({ on })} />
          </label>
          <label>
            <span>
              Gravar quando o jogo abrir
              <small>{recordNote(options.limit_s)}</small>
            </span>
            <Switch checked={options.record} onChange={(record) => change({ record })} />
          </label>
          <div>
            <span>Tempo de cada gravação</span>
            <Pills
              label="Tempo de cada gravação"
              options={LIMITS}
              value={limitOf(options.limit_s)}
              onChange={(limit) => change({ limit_s: Number(limit) || null })}
            />
          </div>
          <label>
            <span>
              Avisar quando esquentar
              <small>
                {options.on ? "Mostra a temperatura no canto da tela" : "Precisa do overlay neste jogo"}
              </small>
            </span>
            <Switch
              checked={options.on && options.warn_hot}
              disabled={!options.on}
              onChange={(warn_hot) => change({ warn_hot })}
            />
          </label>
        </div>
      )}
      <p className="caution">
        <Icon name="atencao" size={22} />
        <span>
          Jogo online com anti-cheat pode bloquear o overlay ou punir sua conta. Nesses jogos, deixe o overlay
          desligado.
        </span>
      </p>
      {problem && <p role="alert">Não consegui guardar a mudança: {problem}</p>}
      <footer>
        <button
          type="button"
          className="button large"
          title="Sai da lista. As gravações ficam guardadas"
          onClick={notGame}
        >
          Não é um jogo
        </button>
        <button type="button" className="button main large" onClick={() => dialog.current?.close()}>
          Pronto
        </button>
      </footer>
    </dialog>
  );
}
