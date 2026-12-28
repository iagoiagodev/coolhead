// "Ver antes e depois": desenhos nossos para o que aparece na tela, palavras para o resto.
import type { IconName } from "./parts";
import {
  effectText,
  preview,
  target,
  TEXTS,
  valueText,
  type TweakId,
  type TweaksInfo,
  type TweakStatus,
  type TweakValue,
} from "./tweaks";
import { Dialog, Notes } from "./TweaksParts";
import type { Chosen } from "./useTweaks";

export const LOCKED: [IconName, string] = [
  "ajustes",
  "Ajustes de privacidade, atualizações e Widgets travam a opção igual nas Configurações, com o aviso de que ela é gerenciada pela organização. Desfazer destrava.",
];

export function PreviewDialog(props: {
  title: string;
  info: TweaksInfo;
  items: TweakStatus[];
  chosen: Chosen;
  close: () => void;
  action?: string;
  act: () => void;
}) {
  const { info, chosen } = props;
  // O que dá para desenhar vem primeiro.
  const items = props.items.toSorted((a, b) => Number(!DRAWINGS[a.tweak]) - Number(!DRAWINGS[b.tweak]));
  const alone = items.length === 1;
  const texts = items.map(({ tweak }) => TEXTS[tweak]);
  return (
    <Dialog title={props.title} wide close={props.close} cancel="Fechar" action={props.action} act={props.act}>
      <div className="previews">
        {items.map((status) => (
          <section key={status.tweak} aria-label={TEXTS[status.tweak].name}>
            {!alone && <h3>{TEXTS[status.tweak].name}</h3>}
            <Sides info={info} status={status} chosen={chosen[status.tweak]} />
          </section>
        ))}
        <Notes
          items={[
            ...(alone ? ([[texts[0].warns ? "atencao" : "app", texts[0].expect]] as [IconName, string][]) : []),
            ...(!alone && texts.some(({ restart }) => restart)
              ? ([["reiniciar", "A preferência de endereço só vale depois de reiniciar o PC."]] as [IconName, string][])
              : []),
            ...(texts.some(({ locks }) => locks)
              ? [
                  alone
                    ? ([
                        "ajustes",
                        "Trava essa opção nas Configurações do Windows, com o aviso de que ela é gerenciada pela organização. Desfazer destrava.",
                      ] as [IconName, string])
                    : LOCKED,
                ]
              : []),
            ["escudo", "Ver aqui não muda nada no PC."],
          ]}
        />
      </div>
    </Dialog>
  );
}

function Sides({ info, status, chosen }: { info: TweaksInfo; status: TweakStatus; chosen?: number | null }) {
  const { tweak } = status;
  const { same, on, before, after } = preview(info, status, chosen);
  if (same) {
    return (
      <div className="sides">
        <Side label="Já está assim" tweak={tweak} value={before} />
      </div>
    );
  }
  return (
    <div className="sides">
      <Side label={on ? "Antes do Coolhead" : "Agora"} tweak={tweak} value={before} />
      <Side label={on ? "Agora" : "Depois"} tweak={tweak} value={after} done />
    </div>
  );
}

function Side({ label, tweak, value, done }: { label: string; tweak: TweakId; value: TweakValue; done?: boolean }) {
  const Drawing = DRAWINGS[tweak];
  const changed = valueText(tweak, value) === valueText(tweak, target(tweak));
  // Na placa, o valor escolhido é que diz o depois.
  const effect = tweak.startsWith("placa") && done ? TEXTS[tweak].effect[1] : effectText(tweak, value);
  return (
    <figure className={done ? "side done" : "side"}>
      <small>{label}</small>
      {Drawing && (
        <svg viewBox="0 0 300 170" aria-hidden="true">
          <rect className="desk" width="300" height="170" rx="14" />
          <Drawing done={changed} />
        </svg>
      )}
      <figcaption>
        <b>{valueText(tweak, value)}</b>
        <span>{effect}</span>
      </figcaption>
    </figure>
  );
}

type Drawing = (props: { done: boolean }) => React.ReactNode;

/** A barra de tarefas, com os programas no meio. */
const Bar = () => (
  <>
    <path className="bar" d="M0 142h300v14a14 14 0 0 1-14 14H14a14 14 0 0 1-14-14Z" />
    {[110, 132, 154, 176].map((x) => (
      <rect key={x} className="thing" x={x} y="149" width="14" height="14" rx="4" />
    ))}
  </>
);

const Widgets: Drawing = ({ done }) => (
  <>
    <Bar />
    {!done && (
      <>
        <rect className="window" x="12" y="14" width="124" height="118" rx="10" />
        <rect className="thing" x="22" y="24" width="104" height="42" rx="7" />
        <circle className="hot" cx="42" cy="45" r="9" />
        <text x="60" y="50">
          23° Sol
        </text>
        {[76, 104].map((y) => (
          <g key={y}>
            <rect className="thing" x="22" y={y} width="26" height="20" rx="5" />
            <path className="line" d={`M56 ${y + 6}h68M56 ${y + 15}h44`} />
          </g>
        ))}
        <rect className="mark" x="8" y="146" width="56" height="20" rx="6" />
        <circle className="hot" cx="20" cy="156" r="5" />
        <text className="small" x="30" y="160">
          23°
        </text>
      </>
    )}
  </>
);

const StartMenu: Drawing = ({ done }) => (
  <>
    <Bar />
    <rect className="window" x="70" y="10" width="160" height="124" rx="10" />
    {[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((index) => (
      <rect
        key={index}
        className="thing"
        x={84 + (index % 5) * 28}
        y={20 + Math.floor(index / 5) * 24}
        width="18"
        height="18"
        rx="5"
      />
    ))}
    <path className="line" d="M84 72h132" />
    {done ? (
      <rect className="empty" x="84" y="82" width="132" height="42" rx="7" />
    ) : (
      <>
        <text className="small" x="84" y="88">
          Recomendações
        </text>
        {[0, 1, 2, 3].map((index) => (
          <g key={index} transform={`translate(${84 + (index % 2) * 68} ${96 + Math.floor(index / 2) * 17})`}>
            <rect className="hot" width="11" height="11" rx="3" />
            <path className="line" d="M17 5.5h40" />
          </g>
        ))}
      </>
    )}
  </>
);

const FILES = [
  ["foto", ".jpg"],
  ["foto", ".exe"],
  ["boleto", ".pdf"],
];
const FileNames: Drawing = ({ done }) => (
  <>
    <rect className="window" x="34" y="16" width="232" height="138" rx="10" />
    <path className="line" d="M34 40h232" />
    {FILES.map(([name, end], index) => (
      <g key={end} transform={`translate(52 ${52 + index * 33})`}>
        <path className="thing" d="M3 0h11l6 6v15a3 3 0 0 1-3 3H3a3 3 0 0 1-3-3V3a3 3 0 0 1 3-3Z" />
        <text className="big" x="32" y="18">
          {name}
          {done && <tspan className="strong">{end}</tspan>}
        </text>
      </g>
    ))}
  </>
);

const EndTask: Drawing = ({ done }) => (
  <>
    <Bar />
    <rect className="mark" x="129" y="146" width="20" height="20" rx="6" />
    <rect className="window" x="74" y={done ? 58 : 86} width="152" height={done ? 78 : 50} rx="9" />
    <text className="big" x="88" y={done ? 80 : 108}>
      Programa
    </text>
    {done && (
      <>
        <rect className="mark" x="80" y="88" width="140" height="21" rx="6" />
        <text className="big strong" x="88" y="103">
          Finalizar tarefa
        </text>
      </>
    )}
    <text className="big" x="88" y="127">
      Fechar janela
    </text>
  </>
);

const Motion: Drawing = ({ done }) => (
  <>
    <Bar />
    <g className={done ? undefined : "opening"}>
      <rect className="window" x="60" y="20" width="180" height="110" rx="10" />
      <path className="line" d="M60 40h180M76 60h100M76 76h140M76 92h84" />
    </g>
    {!done && (
      <>
        <rect className="trail" x="112" y="84" width="76" height="46" rx="8" />
        <rect className="trail" x="86" y="54" width="128" height="76" rx="9" />
      </>
    )}
  </>
);

const DRAWINGS: Partial<Record<TweakId, Drawing>> = {
  widgets: Widgets,
  recomendacoes: StartMenu,
  extensoes: FileNames,
  "finalizar-tarefa": EndTask,
  animacoes: Motion,
};
