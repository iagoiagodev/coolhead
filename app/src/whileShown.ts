import { listen } from "@tauri-apps/api/event";

/**
 * Para avisos que trazem o estado inteiro. Na bandeja a tela não se redesenha a cada um: só o último entra, quando a
 * janela volta. Devolve quem para de ouvir, depois que o aviso já está sendo ouvido.
 */
export async function whileShown<T>(name: string, receive: (state: T) => void) {
  let waiting: { state: T } | null = null;
  const enter = () => {
    if (document.hidden || !waiting) return;
    const { state } = waiting;
    waiting = null;
    receive(state);
  };
  const stop = await listen<T>(name, ({ payload }) => {
    waiting = { state: payload };
    enter();
  });
  document.addEventListener("visibilitychange", enter);
  return () => {
    document.removeEventListener("visibilitychange", enter);
    stop();
  };
}
