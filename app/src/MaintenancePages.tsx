import { useState } from "react";
import {
  CLEAN_TEXTS,
  cleanedText,
  items,
  sizeText,
  startupHint,
  type CleanGroup,
  type StartupProgram,
} from "./maintenance";
import { Icon, Switch } from "./parts";
import { Dialog, Notes, Problem } from "./TweaksParts";
import { openWindows, useCleanup, type Startup } from "./useMaintenance";

export function StartupList({ startup }: { startup: Startup }) {
  const { info, busy, problem } = startup;
  if (!info) return problem ? <Problem text={problem} /> : <p>Lendo os programas...</p>;
  const mine = info.programs.filter((program) => !program.shared);
  const shared = info.programs.filter((program) => program.shared);
  const row = (program: StartupProgram) => {
    const [hint, warns] = startupHint(program.path);
    return (
      <li key={program.id}>
        <span className="what">
          <b>{program.name}</b>
          <small className={warns ? "warns" : undefined}>
            {warns && <Icon name="atencao" size={16} />}
            {hint}
          </small>
        </span>
        <span className="amount">
          {program.memory_bytes == null ? (
            <small>Fechado agora</small>
          ) : (
            <>
              <b>{sizeText(program.memory_bytes)}</b>
              <small>de memória</small>
            </>
          )}
        </span>
        <label className="opens">
          <small>{program.on ? "Abre" : "Não abre"}</small>
          {!program.shared && (
            <>
              <span className="hidden">{program.name}: abrir junto com o Windows</span>
              <Switch
                checked={program.on}
                disabled={busy}
                onChange={(on) => void startup.set([[program.id, on]])}
              />
            </>
          )}
        </label>
      </li>
    );
  };
  return (
    <div className="choices upkeep">
      {problem && <Problem text={problem} />}
      {mine.length > 0 ? (
        <ul className="card mine">{mine.map(row)}</ul>
      ) : (
        <p>Nenhum programa seu abre junto com o Windows.</p>
      )}
      <div className="everyone">
        <span>
          <h2>Para todas as contas do PC</h2>
          <small>Estes, e os da Loja do Windows, só mudam nas Configurações do Windows.</small>
        </span>
        <button type="button" className="button" onClick={() => void openWindows("startup")}>
          Abrir no Windows
        </button>
      </div>
      {shared.length > 0 && <ul className="card">{shared.map(row)}</ul>}
      <footer>
        <p>Desligar aqui não desinstala o programa. A mudança vale na próxima vez que o PC ligar.</p>
      </footer>
    </div>
  );
}

export function CleanupList() {
  const { found, busy, problem, cleaned, clean } = useCleanup();
  const [left, setLeft] = useState<CleanGroup[]>([]);
  const [asking, setAsking] = useState(false);
  if (!found) return problem ? <Problem text={problem} /> : <p>Procurando o que dá para limpar...</p>;
  const chosen = found.filter(({ group, total }) => total && !left.includes(group));
  const bytes = chosen.reduce((sum, group) => sum + group.bytes, 0);
  return (
    <>
    <div className="choices upkeep">
      {problem && <Problem text={problem} />}
      {cleaned && (
        <p className="notice ok" role="status">
          <Icon name="ok" />
          {cleanedText(cleaned)}
        </p>
      )}
      <ul className="card">
        {found.map(({ group, bytes, total }) => (
          <li key={group}>
            <label>
              <input
                type="checkbox"
                checked={total > 0 && !left.includes(group)}
                disabled={busy || !total}
                onChange={() =>
                  setLeft(left.includes(group) ? left.filter((id) => id !== group) : [...left, group])
                }
              />
              <span>
                <b>{CLEAN_TEXTS[group].name}</b>
                <small>{CLEAN_TEXTS[group].about}</small>
              </span>
            </label>
            <span className="amount">
              {total ? (
                <>
                  <b>{sizeText(bytes)}</b>
                  <small>{items(total)}</small>
                </>
              ) : (
                <small>Nada para limpar</small>
              )}
            </span>
          </li>
        ))}
      </ul>
      <footer>
        <p className="final">
          <Icon name="atencao" size={22} />
          {busy ? "Limpando..." : "Não dá para desfazer. Downloads e documentos não entram."}
        </p>
        <button
          type="button"
          className="button main large"
          disabled={busy || !chosen.length}
          onClick={() => setAsking(true)}
        >
          {chosen.length ? `Limpar ${sizeText(bytes)}` : "Limpar"}
        </button>
      </footer>
    </div>
      {asking && (
        <Dialog
          title={`Apagar ${sizeText(bytes)}?`}
          close={() => setAsking(false)}
          cancel="Cancelar"
          action="Apagar"
          act={() => {
            setAsking(false);
            void clean(chosen.map(({ group }) => group));
          }}
        >
          <div className="files" role="group" aria-label="O que vai ser apagado">
            {chosen.map((group) => (
              <section key={group.group}>
                <h3>
                  {CLEAN_TEXTS[group.group].name}: {items(group.total)}, {sizeText(group.bytes)}
                </h3>
                <ol>
                  {group.items.map(([path, bytes]) => (
                    <li key={path}>
                      <span>{path}</span>
                      <span>{sizeText(bytes)}</span>
                    </li>
                  ))}
                </ol>
                {group.total > group.items.length && (
                  <small>E mais {items(group.total - group.items.length)} menores.</small>
                )}
              </section>
            ))}
          </div>
          <Notes
            items={[
              ["atencao", "Não dá para desfazer. Os arquivos não vão para a Lixeira."],
              ["app", "O que estiver em uso fica onde está."],
            ]}
          />
        </Dialog>
      )}
    </>
  );
}
