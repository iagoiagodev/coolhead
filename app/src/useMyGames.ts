import type { Exe, GameOptions, GameOptionsInfo, MyGame, OpenProgram } from "./myGames";
import { DEMO } from "./useBench";
import { useLive } from "./useGameMode";

/** A lista de jogos da pessoa. */
export function useMyGames() {
  const { info, problem, send } = useLive<MyGame[]>("my_games", true, async () => (await import("./demo")).demoMyGames);
  return {
    games: info,
    problem,
    /** Abre a janela do Windows para escolher o arquivo. Nada se a pessoa desistir. */
    add: async (): Promise<Exe | null | undefined> =>
      DEMO ? (await import("./demo")).demoMyGames[0] : send<MyGame | null>("add_game"),
    setIsGame: ({ path, name }: Exe, isGame: boolean) => send("set_is_game", { path, name, isGame }),
  };
}
export type MyGames = ReturnType<typeof useMyGames>;

export const useOpenPrograms = (hidden: boolean) =>
  useLive<OpenProgram[]>("open_programs", true, async () => (await import("./demo")).demoOpenPrograms(hidden), {
    hidden,
  });

export function useGameOptions({ path, name }: Exe) {
  const { info, problem, send } = useLive<GameOptionsInfo>(
    "game_options",
    false,
    async () => (await import("./demo")).demoGameOptions,
    { path },
  );
  return {
    options: info,
    problem,
    set: (options: GameOptions) => send("set_game_options", { path, name, options }),
  };
}
