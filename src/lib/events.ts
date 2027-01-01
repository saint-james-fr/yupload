import { onScopeDispose } from "vue";
import { listen } from "@tauri-apps/api/event";

/** Listens to the back end until the screen goes away. Resolves once every listener is in place. */
export function useBackendEvents(handlers: Record<string, (payload: any) => void>): Promise<unknown> {
  const unlistens: Array<() => void> = [];
  let gone = false;
  onScopeDispose(() => {
    gone = true;
    unlistens.forEach((unlisten) => unlisten());
  });
  return Promise.all(
    Object.entries(handlers).map(async ([name, handle]) => {
      const unlisten = await listen(name, (event) => handle(event.payload));
      if (gone) unlisten();
      else unlistens.push(unlisten);
    }),
  );
}
