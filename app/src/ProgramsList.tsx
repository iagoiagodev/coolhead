import { useState } from "react";
import { format } from "./logic";
import { programAction, programNote, type Exe, type OpenProgram } from "./myGames";
import { Icon, type IconName } from "./parts";
import { useOpenPrograms } from "./useMyGames";

const ICONS: Record<OpenProgram["kind"], IconName> = { game: "jogos", maybe_game: "atencao", app: "app" };
const GB = 1024 ** 3;
const memory = (bytes: number | null) => {
  if (bytes == null) return "—";
  const digits = bytes < 0.05 * GB ? 2 : 1;
  return `${(bytes / GB).toLocaleString("pt-BR", { minimumFractionDigits: digits, maximumFractionDigits: digits })} GB`;
};

/** Os programas abertos e quanto cada um usa agora. */
export function ProgramsList(props: { adjust: (game: Exe) => void; isGame: (game: Exe) => Promise<unknown> }) {
  const { adjust, isGame } = props;
  const [hidden, setHidden] = useState(false);
  const { info: programs, problem, reload } = useOpenPrograms(hidden);
  return (
    <>
      <div className="card games-list programs">
        {programs ? (
          <table>
            <thead>
              <tr>
                <th>Programa</th>
                <th>Processador</th>
                <th>Memória</th>
                <th>Placa de vídeo</th>
                <th>
                  <span className="hidden">O que fazer</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {programs.map((program) => {
                const { name, path, kind, pid } = program;
                const action = programAction(program);
                return (
                  <tr key={path ?? `${name} ${pid}`}>
                    <td title={path ?? undefined}>
                      <div className={kind}>
                        <Icon name={ICONS[kind]} size={24} />
                        <span>
                          {name}
                          <small>{programNote(program)}</small>
                        </span>
                      </div>
                    </td>
                    <td>{format(program.cpu_pct, "pct")}</td>
                    <td>{memory(program.memory_bytes)}</td>
                    <td>{format(program.gpu_pct, "pct")}</td>
                    <td>
                      {action && (
                        <button
                          type="button"
                          className="button"
                          aria-label={`${action === "adjust" ? "Ajustar" : "É um jogo"}: ${name}`}
                          onClick={() => {
                            const game = { path: path!, name };
                            if (action === "adjust") adjust(game);
                            else void isGame(game).then(reload);
                          }}
                        >
                          {action === "adjust" ? "Ajustar" : "É um jogo"}
                        </button>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        ) : (
          <p>{problem ? "Não consegui ver os programas abertos." : "Procurando os programas abertos..."}</p>
        )}
      </div>
      <footer className="programs-end">
        <p>Seu jogo não está na lista? Adicione o arquivo .exe dele.</p>
        <button type="button" aria-pressed={hidden} onClick={() => setHidden(!hidden)}>
          {hidden ? "Esconder os que rodam escondidos" : "Mostrar também os que rodam escondidos"}
        </button>
      </footer>
    </>
  );
}
