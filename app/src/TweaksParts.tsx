import { useEffect, useRef, type ReactNode } from "react";
import { Icon, type IconName } from "./parts";

export const Problem = ({ text }: { text: string }) => (
  <p className="notice atencao" role="alert">
    <Icon name="atencao" />
    {text}
  </p>
);

export const Notes = ({ items }: { items: [IconName, string][] }) => (
  <ul>
    {items.map(([icon, text]) => (
      <li key={text}>
        <Icon name={icon} />
        {text}
      </li>
    ))}
  </ul>
);

export function Dialog(props: {
  title: string;
  children: ReactNode;
  cancel: string;
  /** Sem ação, só dá para fechar. */
  action?: string;
  wide?: boolean;
  disabled?: boolean;
  close: () => void;
  act?: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const safe = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    safe.current?.focus();
  }, []);
  return (
    <dialog ref={dialog} className={props.wide ? "heavy sure wide" : "heavy sure"} aria-labelledby="pergunta" onClose={props.close}>
      <h2 id="pergunta">{props.title}</h2>
      {props.children}
      <footer>
        <button ref={safe} type="button" className="button large" onClick={props.close}>
          {props.cancel}
        </button>
        {props.action && (
          <button type="button" className="button main large" disabled={props.disabled} onClick={props.act}>
            {props.action}
          </button>
        )}
      </footer>
    </dialog>
  );
}
