/** Quanto a linha demora para acabar na boca depois da última peça. */
export const EATING_MS = 600;
/** Quanto a pessoa tem para ler "Pronto" antes de o app abrir sozinho. */
export const READ_MS = 1300;
/** Uma peça que não responde não prende ninguém ali. */
export const MAX_WAIT_MS = 15_000;

/** As boas-vindas acabam sozinhas, uma vez só: depois de tudo pronto, ou quando a espera passa do limite. */
export function startWelcome(show: () => void, enter: () => void) {
  let timer = setTimeout(enter, MAX_WAIT_MS);
  let complete = false;
  return {
    /** A checagem acabou. Repetir não recomeça a contagem. */
    found(still: boolean) {
      if (complete) return;
      complete = true;
      clearTimeout(timer);
      timer = setTimeout(
        () => {
          show();
          timer = setTimeout(enter, READ_MS);
        },
        still ? 0 : EATING_MS,
      );
    },
    stop() {
      complete = true;
      clearTimeout(timer);
    },
  };
}
