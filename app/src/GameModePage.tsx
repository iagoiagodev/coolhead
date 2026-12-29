import { useState } from "react";
import { activeText, activeTitle, cpuText, POWER, PRIORITY, STOPS, waitingText, type Program } from "./gameMode";
import { sizeText } from "./maintenance";
import { Icon, Switch, type IconName } from "./parts";
import { Dialog, Notes, Problem } from "./TweaksParts";
import type { GameMode } from "./useGameMode";
import { openWindows } from "./useMaintenance";

export function GameModePage(props: { mode: GameMode; turnOn: () => void; test: () => void }) {
  const { mode } = props;
  const { info } = mode;
  const [adding, setAdding] = useState<Program[] | null>(null);
  if (!info) return mode.problem ? <Problem text={mode.problem} /> : <p>Lendo o Modo Jogo...</p>;
  const { active } = info;
  const heavy = mode.background?.programs ?? [];
  const listed = (path: string) =>
    info.programs.find((program) => program.path.toLowerCase() === path.toLowerCase());
  const closable = heavy.filter(({ path, can_close }) => can_close && !listed(path)?.close);
  const nothing = !info.priority && !(info.power && info.has_plan) && !info.programs.some(({ close }) => close);
  const problem = mode.problem ?? info.problem;
  const option = (part: "priority" | "power", name: string, about: string, can = true) => (
    <li>
      <label>
        <span>
          <b>{name}</b>
          <small>{about}</small>
        </span>
        <Switch checked={can && info[part]} disabled={!can || !!active} onChange={(on) => void mode.set(part, on)} />
      </label>
    </li>
  );

  return (
    <>
      <div className="choices mode">
        {problem && <Problem text={problem} />}
        {info.recovered && (
          <p className="notice ok" role="status">
            <Icon name="ok" />
            O Modo Jogo ficou ligado da última vez. O Coolhead já desfez.
          </p>
        )}
        <section className="card state">
          <Icon name={active ? "jogos" : "otimizar"} size={32} />
          <div role="status">
            <h2>{active ? activeTitle(active) : "Modo Jogo"}</h2>
            <p>{active ? activeText(active) : waitingText(info)}</p>
          </div>
          {active ? (
            <button type="button" className="button" disabled={info.working} onClick={() => void mode.undo()}>
              Desfazer agora
            </button>
          ) : (
            <label>
              <span className="hidden">Modo Jogo</span>
              <Switch checked={info.on} onChange={(on) => (on ? props.turnOn() : void mode.set("all", false))} />
            </label>
          )}
        </section>
        <div className="pair">
          <section className="card">
            <header>
              <h2>Durante o jogo</h2>
            </header>
            <ul>
              {option(
                "priority",
                "Prioridade alta para o jogo",
                active ? PRIORITY[active.priority] : "O Windows atende o jogo primeiro",
              )}
              {option(
                "power",
                "Plano de alto desempenho",
                active ? POWER[active.power] : info.has_plan ? "Só na tomada. Esquenta e gasta mais" : POWER.missing,
                info.has_plan,
              )}
              <li>
                <span>
                  <b>Segurar notificações</b>
                  <small>O Windows faz isso sozinho</small>
                </span>
                <button
                  type="button"
                  className="button"
                  aria-label="Abrir no Windows: notificações"
                  onClick={() => void openWindows("notifications")}
                >
                  Abrir
                </button>
              </li>
            </ul>
          </section>
          <section className="card">
            <header>
              <h2>Programas de fundo</h2>
              {!active && (
                <button type="button" onClick={() => void mode.programs().then(setAdding, () => setAdding([]))}>
                  Adicionar
                </button>
              )}
            </header>
            {!info.programs.length && !active && (
              <p>Nenhum escolhido. Os que você adicionar fecham quando o jogo abre e voltam quando ele fecha.</p>
            )}
            <ul>
              {active
                ? active.programs.map(({ path, name, memory_bytes, state }) => (
                    <li key={path}>
                      <span>
                        <b title={name}>{name}</b>
                        {memory_bytes != null && (
                          <small>
                            {state === "closed" ? "Usava" : "Usa"} {sizeText(memory_bytes)} de memória
                          </small>
                        )}
                      </span>
                      <span className="stop">{STOPS[state]}</span>
                    </li>
                  ))
                : info.programs.map((program) => (
                    <li key={program.path}>
                      <span>
                        <b title={program.name}>{program.name}</b>
                        <small>
                          {program.memory_bytes == null ? "Fechado agora" : `${sizeText(program.memory_bytes)} de memória`}
                        </small>
                      </span>
                      <select
                        aria-label={`Durante o jogo: ${program.name}`}
                        value={program.close ? "fechar" : "deixar"}
                        onChange={({ target: { value } }) =>
                          void mode.setProgram(program, value === "tirar" ? null : value === "fechar")
                        }
                      >
                        <option value="fechar">Fechar</option>
                        <option value="deixar">Deixar</option>
                        <option value="tirar">Tirar da lista</option>
                      </select>
                    </li>
                  ))}
            </ul>
            {active && !active.programs.length && <p>Nenhum programa fechado neste jogo.</p>}
          </section>
        </div>
        {mode.background && (
          <section className="card busiest">
            <header>
              <h2>Quem mais usou o processador em {mode.background.game}</h2>
              {!active && closable.length > 0 && (
                <button
                  type="button"
                  onClick={() => setAdding(closable.map(({ path, name, memory_bytes }) => ({ path, name, memory_bytes, close: false })))}
                >
                  Escolher quais fechar
                </button>
              )}
            </header>
            {!heavy.length && <p>Nenhum programa de fundo passou de 1%. Fechar programas não deve aliviar o processador neste jogo.</p>}
            <ul>
              {heavy.map(({ path, name, cpu_pct, can_close }) => (
                <li key={path}>
                  <span>
                    <b title={name}>{name}</b>
                    <small>{cpuText(cpu_pct)}, em média</small>
                  </span>
                  <span className="stop">
                    {listed(path)?.close ? "Fecha no Modo Jogo" : can_close ? "Dá para fechar" : "Fica aberto"}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )}
        <section className="card games-on">
          <header>
            <h2>Em quais jogos</h2>
          </header>
          {!info.games.length && <p>Abra um jogo com o Coolhead ligado, e ele aparece aqui.</p>}
          <ul>
            {info.games.map((game) => (
              <li key={game.path}>
                <label>
                  <span>
                    <b title={game.name}>{game.name}</b>
                  </span>
                  <Switch checked={game.on} onChange={(on) => void mode.setGame(game, on)} />
                </label>
              </li>
            ))}
          </ul>
        </section>
        <footer>
          <p>
            Programa com algo sem salvar fica aberto, e o Coolhead avisa. Se o PC desligar no meio, tudo é desfeito
            quando o Coolhead abrir de novo.
          </p>
          <button type="button" className="button main" disabled={nothing || !info.games.length} onClick={props.test}>
            Testar FPS no jogo
          </button>
        </footer>
      </div>
      {adding && <Add list={adding} close={() => setAdding(null)} mode={mode} />}
    </>
  );
}

function Add({ list, close, mode }: { list: Program[]; close: () => void; mode: GameMode }) {
  const [chosen, setChosen] = useState<string[]>([]);
  const add = async () => {
    close();
    for (const program of list) if (chosen.includes(program.path)) await mode.setProgram(program, true);
  };
  return (
    <Dialog
      title="Quais fechar durante o jogo?"
      close={close}
      cancel="Cancelar"
      action="Adicionar"
      disabled={!chosen.length}
      act={() => void add()}
    >
      {list.length ? (
        <div className="pick" role="group" aria-label="Programas abertos">
          {list.map(({ path, name, memory_bytes }) => (
            <label key={path}>
              <input
                type="checkbox"
                checked={chosen.includes(path)}
                onChange={() =>
                  setChosen(chosen.includes(path) ? chosen.filter((other) => other !== path) : [...chosen, path])
                }
              />
              <b>{name}</b>
              <small>{memory_bytes != null && sizeText(memory_bytes)}</small>
            </label>
          ))}
        </div>
      ) : (
        <p>Nenhum programa aberto pode entrar na lista. Abra o que você quer fechar e tente de novo.</p>
      )}
      <Notes
        items={[
          ["app", "Só aparecem os programas com janela aberta."],
          ["escudo", "Programas do Windows, antivírus, anti-cheat e drivers ficam de fora."],
        ]}
      />
    </Dialog>
  );
}

/** Ligar muda o PC sozinho depois, então a pessoa confirma o que vai acontecer. */
export function TurnOnMode({ mode, close }: { mode: GameMode; close: () => void }) {
  const info = mode.info;
  if (!info) return null;
  const closing = info.programs.filter((program) => program.close).map(({ name }) => name);
  const notes: [IconName, string][] = [
    [
      "app",
      closing.length
        ? `Pedir para fechar: ${closing.join(", ")}. Depois, abrir de novo.`
        : "Nenhum programa será fechado.",
    ],
  ];
  if (info.power && info.has_plan) {
    notes.unshift(["otimizar", "Usar o plano de alto desempenho. O PC esquenta e gasta mais."]);
  }
  if (info.priority) notes.unshift(["jogos", "Pôr o jogo em prioridade alta."]);
  return (
    <Dialog
      title="Ligar o Modo Jogo?"
      close={close}
      cancel="Cancelar"
      action="Ligar"
      act={() => {
        close();
        void mode.set("all", true);
      }}
    >
      <p>Quando um dos jogos escolhidos abrir, o Coolhead vai fazer isto sozinho e desfazer quando ele fechar.</p>
      <Notes items={notes} />
    </Dialog>
  );
}
