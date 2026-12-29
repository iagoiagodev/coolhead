import { useState } from "react";
import { capital } from "./bench";
import { allOn, canTest, canTestBefore, shortResult, subjectTitle, testNumber, type Subject, type Test } from "./comparison";
import { Result, Running, StartTest } from "./ComparisonPage";
import { GameModePage, TurnOnMode } from "./GameModePage";
import { CleanupList, StartupList } from "./MaintenancePages";
import type { StartupChange } from "./maintenance";
import type { Hotkey } from "./panel";
import { Cunha, Icon, Pills, type IconName } from "./parts";
import {
  already,
  cardProblem,
  cardRange,
  count,
  endText,
  groupsOf,
  moment,
  recommended,
  target,
  TEXTS,
  undoneText,
  valueText,
  type Group,
  type Level,
  type TweakId,
  type TweaksInfo,
  type TweakStatus,
} from "./tweaks";
import { LOCKED, PreviewDialog } from "./PreviewDialog";
import { Dialog, Notes, Problem } from "./TweaksParts";
import { useComparison, useGameMode, type GameMode } from "./useGameMode";
import { useStartup, type Startup } from "./useMaintenance";
import type { SessionList } from "./useSessions";
import { useTweaks, type Chosen, type Tweaks } from "./useTweaks";

const LEVELS = [
  ["recomendado", "Recomendado"],
  ["avancado", "Avançado"],
] as const;

export function TweaksPage({ sessions, hotkey }: { sessions: SessionList; hotkey: Hotkey | null }) {
  const tweaks = useTweaks();
  const startup = useStartup();
  const { info, question } = tweaks;
  const [section, setSection] = useState<Section>("jogos");
  const mode = useGameMode(section === "modo-jogo");
  const comparison = useComparison();
  /** O teste na tela, pelo número: ele continua o mesmo quando termina. */
  const [shown, setShown] = useState<number | null>(null);
  const [testing, setTesting] = useState<Subject | null>(null);
  const [turningOn, setTurningOn] = useState(false);
  const [level, setLevel] = useState<Level>("recomendado");
  const [changes, setChanges] = useState(false);
  const [chosen, setChosen] = useState<Chosen>({});
  const [confirming, setConfirming] = useState(false);
  /** O antes e depois na tela: de um ajuste, ou do conjunto escolhido. */
  const [preview, setPreview] = useState<TweakId | "chosen" | null>(null);

  // O que foi ligado, ou mudou por fora, sai da escolha.
  const open = (id: TweakId) => {
    const status = info?.items.find((item) => item.tweak === id);
    return info && status && !status.on && !already(info, status);
  };
  const ready = Object.fromEntries(
    Object.entries(chosen).filter(([id]) => open(id as TweakId)),
  ) as Chosen;
  const apply = async (what: Chosen, turnOnProtection?: boolean) => {
    setConfirming(false);
    if (await tweaks.apply(what, turnOnProtection)) setChosen({});
  };

  const openTest = comparison.info?.open;
  const running = shown != null && openTest?.id === shown ? openTest : null;
  const result = (shown != null && comparison.info?.done.find((test) => test.id === shown)) || null;
  /** Os da placa voltam com o mesmo valor do teste: com outro, a comparação não valeria. */
  const chooseAll = ({ what }: Test, list: TweakId[]) => {
    const last = (id: TweakId) => {
      const tested = what?.kind === "tweaks" && what.list.find(({ tweak }) => tweak === id)?.after;
      const value = tested || info?.entries.find(({ tweak }) => tweak === id)?.after;
      return id.startsWith("placa") && typeof value === "object" && "number" in value ? value.number : null;
    };
    setChosen(Object.fromEntries(list.map((id) => [id, last(id)])));
    setConfirming(true);
  };
  const back = () => setShown(null);
  /** Os dois botões do resultado: o de voltar ao que era e o de ficar com o que foi testado. */
  const choicesFor = (test: Test): [[string, () => void], [string, () => void]] => {
    const { subject, game } = test;
    if (subject.kind === "game-mode") {
      const on = mode.info?.on && mode.info.games.some((other) => other.on && other.path === game.path);
      const named = { path: game.path ?? "", name: game.name };
      return on
        ? [["Desligar neste jogo", () => void mode.setGame(named, false).then(back)], ["Manter ligado", back]]
        : [
            ["Deixar desligado", back],
            [
              "Ligar neste jogo",
              () => {
                void mode.setGame(named, true);
                if (!mode.info?.on) setTurningOn(true);
                setSection("modo-jogo");
                back();
              },
            ],
          ];
    }
    const { tweaks: list } = subject;
    const some = list.length > 1 ? "ajustes" : "ajuste";
    return info && allOn(info, list)
      ? [[`Desfazer ${some}`, () => void tweaks.undo(list)], ["Manter assim", back]]
      : [["Deixar desligado", back], ["Ligar de novo", () => chooseAll(test, list)]];
  };

  return (
    <div className="page tweaks">
      {info && running && (
        <Running
          comparison={comparison}
          test={running}
          sessions={sessions}
          hotkey={hotkey}
          back={back}
          busy={tweaks.busy}
          change={(on) => {
            if (running.subject.kind !== "tweaks") return;
            if (on) chooseAll(running, running.subject.tweaks);
            else void tweaks.undo(running.subject.tweaks);
          }}
        />
      )}
      {info && result && (
        <Result
          key={result.id}
          test={result}
          back={back}
          again={() => setTesting(result.subject)}
          choices={choicesFor(result)}
        />
      )}
      {(running || result) && tweaks.problem && <Problem text={tweaks.problem} />}
      {testing && mode.info && (
        <StartTest
          subject={testing}
          mode={mode.info}
          hasOpen={!!openTest}
          close={() => setTesting(null)}
          start={(game) => {
            setTesting(null);
            setChosen({});
            void comparison.start(testing, game).then((id) => {
              if (id == null) return;
              setChanges(false);
              setShown(id);
            });
          }}
        />
      )}
      {turningOn && <TurnOnMode mode={mode} close={() => setTurningOn(false)} />}
      {info && !running && !result && comparison.problem && <Problem text={comparison.problem} />}
      {info && !running && !result && openTest && (
        <p className="notice going">
          <Icon name="testes" />
          <span>
            Teste em andamento em {openTest.game.name}: {testNumber(openTest)} de 6
          </span>
          <button type="button" className="button" onClick={() => setShown(openTest.id)}>
            Continuar
          </button>
        </p>
      )}
      {info && !changes && !running && !result && (
        <List
          tweaks={tweaks}
          startup={startup}
          info={info}
          section={section}
          setSection={setSection}
          level={level}
          setLevel={setLevel}
          mode={mode}
          turnOn={() => setTurningOn(true)}
          test={setTesting}
          chosen={ready}
          choose={setChosen}
          confirm={() => setConfirming(true)}
          preview={setPreview}
          openChanges={() => setChanges(true)}
        />
      )}
      {info && changes && !running && !result && (
        <Changes
          tweaks={tweaks}
          startup={startup}
          info={info}
          back={() => setChanges(false)}
          done={comparison.info?.done ?? []}
          show={setShown}
          test={setTesting}
        />
      )}
      {!info && (
        <>
          <header>
            <h1>Otimizações</h1>
          </header>
          {tweaks.problem ? <Problem text={tweaks.problem} /> : <p>Lendo os ajustes do Windows...</p>}
        </>
      )}
      {info && preview === "chosen" && (
        <PreviewDialog
          title={`Antes e depois de ${count(Object.keys(ready).length)}`}
          info={info}
          items={info.items.filter(({ tweak }) => ready[tweak] !== undefined)}
          chosen={ready}
          close={() => setPreview(null)}
          action={`Aplicar ${count(Object.keys(ready).length)}`}
          act={() => {
            setPreview(null);
            setConfirming(true);
          }}
        />
      )}
      {info && preview && preview !== "chosen" && (
        <PreviewDialog
          title={TEXTS[preview].name}
          info={info}
          items={info.items.filter(({ tweak }) => tweak === preview)}
          chosen={ready}
          close={() => setPreview(null)}
          action={
            !open(preview) || tweaks.busy
              ? undefined
              : ready[preview] === undefined
                ? "Marcar este ajuste"
                : "Tirar da escolha"
          }
          act={() => {
            const { [preview]: old, ...others } = ready;
            const status = info.items.find(({ tweak }) => tweak === preview)!;
            setChosen(
              old === undefined
                ? { ...ready, [preview]: cardRange(info, status)?.suggested ?? null }
                : others,
            );
            setPreview(null);
          }}
        />
      )}
      {info && confirming && (
        <Confirm info={info} chosen={ready} close={() => setConfirming(false)} apply={() => void apply(ready)} />
      )}
      {question?.kind === "protection" && (
        <Dialog
          title="Nada foi mudado ainda"
          close={tweaks.closeQuestion}
          cancel="Cancelar"
          action="Ligar proteção e tentar de novo"
          act={() => void apply(question.chosen, true)}
        >
          <p>
            O Windows não criou o ponto de restauração porque a Proteção do Sistema está desligada no disco
            do Windows. Sem ele, o Coolhead não aplica ajustes.
          </p>
          <Notes
            items={[
              [
                "disco",
                "Ligar a proteção usa uma parte do disco para guardar os pontos. O Windows escolhe o tamanho.",
              ],
              ["app", "Se o Windows pedir sua permissão de novo, aceite."],
            ]}
          />
        </Dialog>
      )}
      {question?.kind === "changed" && (
        <Dialog
          title="Outro programa mudou isto depois"
          close={tweaks.closeQuestion}
          cancel="Deixar como está"
          action="Voltar mesmo assim"
          act={() => void tweaks.undo(question.list, true)}
        >
          <p>Desfazer apaga a mudança mais nova e volta ao valor de antes do Coolhead.</p>
          <ValueRows
            rows={question.changed.map((id) => [
              id,
              info?.items.find((item) => item.tweak === id)?.now,
              info?.entries.find((entry) => entry.tweak === id && entry.state === "on")?.before,
            ])}
          />
        </Dialog>
      )}
    </div>
  );
}

type Tool = "modo-jogo" | "inicializacao" | "limpeza";
type Section = Group | Tool;
const TOOLS: [Tool, string, IconName][] = [
  ["modo-jogo", "Modo Jogo", "otimizar"],
  ["inicializacao", "Inicialização", "ligar"],
  ["limpeza", "Limpeza", "limpar"],
];
const ABOUT: Record<Tool, string> = {
  "modo-jogo": "O Modo Jogo só vale enquanto um jogo está aberto.",
  inicializacao: "Programas que abrem junto com o Windows.",
  limpeza: "Libera espaço no disco do Windows. Não aumenta o FPS.",
};

function List(props: {
  tweaks: Tweaks;
  startup: Startup;
  info: TweaksInfo;
  section: Section;
  setSection: (section: Section) => void;
  level: Level;
  setLevel: (level: Level) => void;
  mode: GameMode;
  turnOn: () => void;
  test: (subject: Subject) => void;
  chosen: Chosen;
  choose: (chosen: Chosen) => void;
  confirm: () => void;
  preview: (what: TweakId | "chosen") => void;
  openChanges: () => void;
}) {
  const { tweaks, info, chosen, choose, section, setSection, level } = props;
  const groups = groupsOf(level, info.items);
  const tool = TOOLS.find(([id]) => id === section)?.[0] ?? null;
  // Rede só existe no Avançado: trocar de nível leva ao primeiro grupo que tem.
  const current = tool ? null : (groups.find(({ id }) => id === section) ?? groups[0]);
  const problem = cardProblem(info);
  const total = Object.keys(chosen).length;
  // O que foi marcado no outro nível não está à vista, mas vai junto.
  const here = groups.flatMap(({ items }) => items).filter(({ tweak }) => chosen[tweak] !== undefined).length;
  const elsewhere = total - here;
  const missing = recommended(info).filter((id) => chosen[id] === undefined);
  const testable = (Object.keys(chosen) as TweakId[]).filter(canTestBefore);
  const toggle = (id: TweakId, value: number | null) => {
    const { [id]: old, ...others } = chosen;
    choose(old === undefined ? { ...chosen, [id]: value } : others);
  };
  const item = (id: Section, name: string, icon: IconName, picked = 0) => (
    <button
      key={id}
      type="button"
      aria-current={id === (tool ?? current?.id) ? "page" : undefined}
      onClick={() => setSection(id)}
    >
      <Icon name={icon} />
      {name}
      {picked > 0 && (
        <span className="picked">
          {picked}
          <span className="hidden"> {picked === 1 ? "escolhido" : "escolhidos"}</span>
        </span>
      )}
    </button>
  );

  return (
    <>
      <header>
        <div>
          <h1>Otimizações</h1>
          <p>
            {tool ? ABOUT[tool] : "Ajustes do Windows. Todos podem ser desfeitos."}
          </p>
        </div>
        <div className="tools">
          {!tool && <Pills label="Nível" options={LEVELS} value={level} onChange={props.setLevel} />}
          <button type="button" className="button" onClick={props.openChanges}>
            <Icon name="historico" />O que mudou
          </button>
        </div>
      </header>
      {info.recovered && !tool && (
        <p className="notice ok" role="status">
          <Icon name="ok" />
          Um ajuste ficou pela metade da última vez. O que dava para voltar sozinho já voltou.
        </p>
      )}
      {tweaks.problem && !tool && <Problem text={tweaks.problem} />}
      <div className="columns">
        <nav className="sections" aria-label="Otimizações">
          {TOOLS.map(([id, name, icon]) => item(id, name, icon))}
          <h2>Ajustes do Windows</h2>
          {groups.map(({ id, name, icon, items }) =>
            item(id, name, icon, items.filter(({ tweak }) => chosen[tweak] !== undefined).length),
          )}
          <small>Defender, Windows Update e firewall não são alterados.</small>
        </nav>
        {tool === "modo-jogo" && (
          <GameModePage mode={props.mode} turnOn={props.turnOn} test={() => props.test({ kind: "game-mode" })} />
        )}
        {tool === "inicializacao" && <StartupList startup={props.startup} />}
        {tool === "limpeza" && <CleanupList />}
        {current && (
          <div className="choices">
            <div className="picks">
              <p>Marque em quantos grupos quiser. Tudo é aplicado junto.</p>
              <button
                type="button"
                className="button"
                disabled={!missing.length || tweaks.busy}
                onClick={() => choose({ ...chosen, ...Object.fromEntries(missing.map((id) => [id, null])) })}
              >
                Marcar recomendados
              </button>
              <button
                type="button"
                className="button"
                disabled={!total || tweaks.busy}
                onClick={() => choose({})}
              >
                Limpar escolha
              </button>
            </div>
            {current.id === "placa" && problem && (
              <p className="notice">
                <Icon name="gpu" />
                {problem}
              </p>
            )}
            {current.items.length > 0 && (
            <ul className="card">
              {current.items.map((status) => (
                <Row
                  key={status.tweak}
                  info={info}
                  status={status}
                  chosen={chosen[status.tweak]}
                  busy={tweaks.busy}
                  toggle={(value) => toggle(status.tweak, value)}
                  pick={(value) => choose({ ...chosen, [status.tweak]: value })}
                  undo={() => void tweaks.undo([status.tweak])}
                  preview={() => props.preview(status.tweak)}
                />
              ))}
            </ul>
            )}
            <footer>
              <p role="status">
                {tweaks.busy
                  ? tweaks.testing
                    ? "Testando a placa aos poucos. Leva até 5 minutos, e você pode parar."
                    : "Trabalhando. Criar o ponto de restauração leva até um minuto."
                  : total
                    ? `${total} ${total === 1 ? "escolhido" : "escolhidos"}${elsewhere ? `, ${elsewhere} em ${level === "avancado" ? "Recomendado" : "Avançado"}` : ""}`
                    : "Nada escolhido"}
              </p>
              {tweaks.testing && (
                <button type="button" className="button large" onClick={() => void tweaks.stopTest()}>
                  Parar o teste
                </button>
              )}
              {total > 0 && !tweaks.busy && (
                <button type="button" className="button large" onClick={() => props.preview("chosen")}>
                  Ver antes e depois
                </button>
              )}
              {testable.length > 0 && testable.length === total && !tweaks.busy && (
                <button
                  type="button"
                  className="button large"
                  onClick={() => props.test({ kind: "tweaks", tweaks: testable })}
                >
                  Testar FPS no jogo
                </button>
              )}
              <button
                type="button"
                className="button main large"
                disabled={!total || tweaks.busy}
                onClick={props.confirm}
              >
                {total ? `Aplicar ${count(total)}` : "Aplicar"}
              </button>
            </footer>
          </div>
        )}
      </div>
    </>
  );
}

const Expect = ({ label, note, warns }: { label: string; note: string; warns: boolean }) => (
  <div className="expect">
    <small className={warns ? "warns" : undefined}>
      {warns && <Icon name="atencao" size={16} />}
      {label}
    </small>
    <span>{note}</span>
  </div>
);

function Row(props: {
  info: TweaksInfo;
  status: TweakStatus;
  /** `undefined`: não escolhido. */
  chosen: number | null | undefined;
  busy: boolean;
  toggle: (value: number | null) => void;
  pick: (value: number) => void;
  undo: () => void;
  preview: () => void;
}) {
  const { info, status, chosen, busy } = props;
  const { tweak, now, on, changed } = status;
  const text = TEXTS[tweak];
  const range = cardRange(info, status);
  const same = already(info, status);
  const value = chosen ?? range?.suggested ?? null;
  const [label, note, warns] = changed
    ? ["Atenção", `Outro programa mudou: ${valueText(tweak, now)}`, true]
    : status.unsure
      ? ["Pode não valer mais", "Desfaça e aplique de novo. A placa não diz se o teto continua", true]
    : on
      ? [
          "Ligado pelo Coolhead",
          `Agora: ${valueText(tweak, now)}${text.restart ? ". Vale depois de reiniciar" : text.watched ? ". Vale com o Coolhead aberto" : range ? ". Vale até reiniciar o PC" : ""}`,
          false,
        ]
      : same
        ? [text.watched ? "Outro programa já mudou" : "Já está assim", `Agora: ${valueText(tweak, now)}`, false]
        : [text.warns ? "Atenção" : "O que esperar", text.expect, !!text.warns];
  return (
    <li>
      <label>
        {on || same ? (
          <Icon name="ok" size={26} />
        ) : (
          <input
            type="checkbox"
            checked={chosen !== undefined}
            disabled={busy}
            onChange={() => props.toggle(value)}
          />
        )}
        <span>
          <b>{text.name}</b>
          <small>{text.about}</small>
          {text.locks && <small>Trava essa opção nas Configurações do Windows</small>}
        </span>
      </label>
      <Expect label={label} note={note} warns={warns} />
      <div className="does">
        {on ? (
          <button
            type="button"
            className="undo"
            aria-label={`Desfazer: ${text.name}`}
            disabled={busy}
            onClick={props.undo}
          >
            Desfazer
          </button>
        ) : (
          range &&
          value != null &&
          !same && (
            <select
              aria-label={`Valor: ${text.name}`}
              value={value}
              disabled={busy}
              onChange={(event) => props.pick(Number(event.target.value))}
            >
              {options(tweak, range).map((option) => (
                <option key={option} value={option}>
                  {valueText(tweak, { number: option })}
                </option>
              ))}
            </select>
          )
        )}
        <button
          type="button"
          className="see"
          aria-label={`Ver antes e depois: ${text.name}`}
          onClick={props.preview}
        >
          Ver antes e depois
        </button>
      </div>
    </li>
  );
}

/** De cima para baixo. O clock anda de 105 em 105 MHz: de 15 em 15 a lista fica enorme. */
function options(tweak: TweakId, { min, max, step }: { min: number; max: number; step: number }) {
  const jump = tweak === "placa-clock" ? step * 7 : step;
  return Array.from({ length: Math.floor((max - min) / jump) + 1 }, (_, index) => max - index * jump);
}

type Values = [TweakId, TweaksInfo["items"][number]["now"] | undefined, TweaksInfo["items"][number]["now"] | undefined];
const ValueRows = ({ rows }: { rows: Values[] }) => (
  <dl>
    {rows.map(([id, from, to]) => (
      <div key={id}>
        <dt>{TEXTS[id].short}</dt>
        <dd>{from && valueText(id, from)}</dd>
        <dd>
          {to && valueText(id, to)}
          {from && to && valueText(id, from) === valueText(id, to) && ", como era antes"}
        </dd>
      </div>
    ))}
  </dl>
);

const CARD: [IconName, string] = [
  "gpu",
  "Na placa: menos calor, consumo e barulho, com possível perda pequena de desempenho. Ao reiniciar o PC, ela volta ao de fábrica.",
];
const WATCHED: [IconName, string][] = [
  ["testes", "A placa é testada por até 5 minutos. Se travar, errar ou chegar a 3 °C do limite de calor, ela volta ao de fábrica."],
  ["gpu", "O clock a mais e a ventoinha só valem com o Coolhead aberto. Se ele fechar, a placa volta ao de fábrica."],
];

function Confirm(props: { info: TweaksInfo; chosen: Chosen; close: () => void; apply: () => void }) {
  const { info, chosen } = props;
  const items = info.items.filter(({ tweak }) => chosen[tweak] !== undefined);
  return (
    <Dialog
      title={`Aplicar ${count(items.length)}?`}
      close={props.close}
      cancel="Cancelar"
      action="Criar ponto e aplicar"
      act={props.apply}
    >
      <ValueRows
        rows={items.map(({ tweak, now }) => [tweak, now, target(tweak, chosen[tweak] ?? undefined)])}
      />
      <Notes
        items={[
          ["escudo", "Primeiro, o Coolhead cria um ponto de restauração. Se falhar, nada muda."],
          ["app", "Se o Windows pedir sua permissão de administrador, aceite."],
          ...(chosen["placa-energia"] !== undefined || chosen["placa-clock"] !== undefined ? [CARD] : []),
          ...(items.some(({ tweak }) => TEXTS[tweak].watched) ? WATCHED : []),
          ...(info.card?.offset && chosen["placa-nucleo"] !== undefined
            ? ([["testes", `O clock sobe de ${info.card.offset.step} em ${info.card.offset.step} MHz, com um teste em cada passo. O máximo é +${info.card.offset.max} MHz.`]] as [IconName, string][])
            : []),
          ["jogos", "Se um jogo estiver aberto, feche e abra de novo depois."],
          ...(items.some(({ tweak }) => TEXTS[tweak].restart)
            ? ([["reiniciar", "A preferência de endereço só vale depois de reiniciar o PC."]] as [IconName, string][])
            : []),
          ...(items.some(({ tweak }) => TEXTS[tweak].locks) ? [LOCKED] : []),
        ]}
      />
    </Dialog>
  );
}

function Changes(props: {
  tweaks: Tweaks;
  startup: Startup;
  info: TweaksInfo;
  back: () => void;
  done: Test[];
  show: (id: number) => void;
  test: (subject: Subject) => void;
}) {
  const { tweaks, startup, info, back, done } = props;
  const today = new Date();
  const on = info.items.filter((item) => item.on).map((item) => item.tweak);
  const testable = info.items.filter((item) => item.on && !item.changed && canTest(item.tweak));
  const programs = startup.info?.changes ?? [];
  const switched = programs.filter((change) => change.until == null);
  const busy = tweaks.busy || startup.busy;
  const turnBack = (list: StartupChange[]) => startup.set(list.map((change) => [change.id, !change.on]));
  const undoAll = async () => {
    if (switched.length) await turnBack(switched);
    if (on.length) await tweaks.undo(on);
  };
  const rows = [
    ...info.entries.map((entry) => {
      const { tweak, before, after, at, state } = entry;
      const status = info.items.find((item) => item.tweak === tweak);
      const now = status?.now ?? (state === "on" ? after : before);
      return {
        key: `${tweak}${at}`,
        at,
        name: TEXTS[tweak].name,
        values: `${TEXTS[tweak].watched && state !== "on" ? `Estava: ${valueText(tweak, after)}` : `Antes: ${valueText(tweak, before)}`}. Agora: ${valueText(tweak, now)}`,
        end: state === "on" ? null : endText(entry, today),
        undo: () => void tweaks.undo([tweak]),
      };
    }),
    ...programs.map((change) => {
      const now = change.until == null ? change.on : !change.on;
      const opens = (on: boolean) => (on ? "Abre com o Windows" : "Não abre com o Windows");
      return {
        key: `${change.id}${change.at}`,
        at: change.at,
        name: change.name,
        values: `Antes: ${opens(!change.on)}. Agora: ${opens(now)}`,
        end: change.until == null ? null : undoneText(change.until, today),
        undo: () => void turnBack([change]),
      };
    }),
  ].sort((a, b) => b.at - a.at);
  // Com um só, o Desfazer da linha já faz tudo.
  const single = on.length + switched.length === 1 && rows.some(({ end }) => end == null);
  const now = [
    on.length && `${count(on.length)} ${on.length === 1 ? "ligado" : "ligados"}`,
    switched.length &&
      `${switched.length} ${switched.length === 1 ? "programa mudado" : "programas mudados"} na inicialização`,
  ].filter(Boolean);
  return (
    <>
      <header>
        <div>
          <h1>O que mudou</h1>
          <p>
            {now.length
              ? `${now.join(" e ")}. Desfazer volta ao que estava antes.`
              : "Nenhum ajuste ligado pelo Coolhead."}
          </p>
        </div>
        <div className="tools">
          <button type="button" className="button" onClick={back}>
            Voltar aos ajustes
          </button>
          {now.length > 0 && !single && (
            <button type="button" className="button main" disabled={busy} onClick={() => void undoAll()}>
              Desfazer tudo
            </button>
          )}
        </div>
      </header>
      {tweaks.problem && <Problem text={tweaks.problem} />}
      {startup.problem && <Problem text={startup.problem} />}
      {rows.length ? (
        <ul className="card changes">
          {rows.map(({ key, at, name, values, end, undo }) => (
            <li key={key}>
              <span>
                <b>{name}</b>
                <small>{values}</small>
              </span>
              <span>
                {capital(moment(at, today))}
                <small>Você</small>
              </span>
              {end == null ? (
                <button
                  type="button"
                  className="button"
                  aria-label={`Desfazer: ${name}`}
                  disabled={busy}
                  onClick={undo}
                >
                  <Icon name="desfazer" />
                  Desfazer
                </button>
              ) : (
                <small>{end}</small>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <div className="card nothing">
          <Cunha size={64} mouth="closed" />
          <h2>Nada mudado</h2>
          <p>Quando você aplicar um ajuste, ele aparece aqui com o valor de antes e o Desfazer.</p>
        </div>
      )}
      {(testable.length > 0 || done.length > 0) && (
        <section className="card tested">
          <header>
            <span>
              <h2>Fez diferença?</h2>
              <small>Meça o FPS no mesmo trecho do jogo, com e sem os ajustes, e compare.</small>
            </span>
            {testable.length > 0 && (
              <button
                type="button"
                className="button"
                onClick={() => props.test({ kind: "tweaks", tweaks: testable.map(({ tweak }) => tweak) })}
              >
                Testar FPS no jogo
              </button>
            )}
          </header>
          <ul>
            {done.map((test) => (
              <li key={test.id}>
                <span>
                  <b>{subjectTitle(test.subject)}</b>
                  <small>
                    {test.game.name}, {moment(test.id, today)}
                  </small>
                </span>
                <span>{shortResult(test)}</span>
                <button
                  type="button"
                  className="button"
                  aria-label={`Ver: ${subjectTitle(test.subject)} em ${test.game.name}`}
                  onClick={() => props.show(test.id)}
                >
                  Ver
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {info.restore_point != null && (
        <div className="card point">
          <Icon name="escudo" size={22} />
          <span>
            <b>Ponto de restauração</b>
            <small>Criado {moment(info.restore_point, today)}, antes dos ajustes</small>
          </span>
          <button type="button" className="button" onClick={() => void tweaks.openRestore()}>
            Abrir no Windows
          </button>
        </div>
      )}
    </>
  );
}
