/** Fake Tauri backend for tests: IPC commands and events, no native process. */
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { flushPromises, mount } from "@vue/test-utils";
import { defineComponent } from "vue";

type Handler = (args: any) => unknown;

export function fakeBackend(handlers: Record<string, Handler> = {}) {
  const calls: Array<{ cmd: string; args: any }> = [];
  const all: Record<string, Handler> = {
    get_app_preferences: () => ({
      description_template_blocks: [{ id: "a", type: "tag", enabled: true, tagKey: "artist" }],
    }),
    set_app_preferences: () => null,
    check_youtube_auth: () => true,
    check_discogs_auth: () => false,
    list_youtube_playlists: () => [],
    get_upload_history: () => [],
    save_upload_history: () => null,
    ...handlers,
  };
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      return all[cmd]?.(args) ?? null;
    },
    { shouldMockEvents: true },
  );
  return {
    calls,
    called: (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    reset: clearMocks,
  };
}

/** Runs a composable inside a mounted component so lifecycle hooks fire. */
export async function mountComposable<T>(setup: () => T) {
  let result!: T;
  const wrapper = mount(
    defineComponent({
      setup() {
        result = setup();
        return () => null;
      },
    }),
  );
  await flushPromises();
  return { result, wrapper };
}

/** A promise resolved from the outside, to hold a backend command mid-flight. */
export function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}
