// Encaixe dos sons do app. Nunca tocam em alerta de temperatura.

export type Moment = "start" | "stop" | "test_end" | "record";
/** Arquivos de menos de 300 ms. Sem arquivo, o momento fica em silêncio. */
const FILES: Partial<Record<Moment, string>> = {};
export const HAS_SOUNDS = Object.keys(FILES).length > 0;

export function play(moment: Moment, on: boolean) {
  const file = FILES[moment];
  if (on && file) void new Audio(file).play().catch(() => {});
}
