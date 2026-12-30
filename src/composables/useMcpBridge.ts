/** Answers the requests of the MCP server that need the screens. */
import { nextTick, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { BatchController, BatchUpdate } from "../lib/mcp/batch";
import { usePreferences, type AppPreferences } from "./usePreferences";
import { addSession, removeSession, sessions, type UploadSession, type UploadView } from "./useUploadJobs";

type Screen = { batch: BatchController };

const AUDIO = /\.(mp3|wav|flac|aac|m4a|ogg)$/i;
const VIDEO = /\.(mp4|mov|avi|mkv|webm)$/i;

export function useMcpBridge(screens: Map<number, unknown>) {
  const screenOf = (session: UploadSession) => screens.get(session.id) as Screen | undefined;

  const find = (id: number) => {
    const session = sessions.find((s) => s.id === id);
    const screen = session && screenOf(session);
    if (!session || !screen) throw new Error("No such batch. get_context lists the batches in progress.");
    return { session, screen };
  };

  const state = (session: UploadSession) => ({
    batch_id: session.id,
    state: session.state,
    phase: session.state === "running" ? session.label : null,
    ...screenOf(session)!.batch.read(),
  });

  const handlers: Record<string, (params: any) => unknown> = {
    list_batches: () =>
      sessions
        .filter((s) => s.filled)
        .map((s) => ({ batch_id: s.id, kind: s.view === "upload" ? "video" : "audio", state: s.state })),

    create_batch: async ({ files }: { files: string[] }) => {
      const view: UploadView | null = !files.length
        ? null
        : files.every((f) => AUDIO.test(f))
          ? "unified-upload"
          : files.every((f) => VIDEO.test(f))
            ? "upload"
            : null;
      if (!view) throw new Error("Give audio files or video files, not both and not anything else");
      // A screen opened while signed out sends the user back to the menu.
      if (!(await invoke<boolean>("check_youtube_auth"))) {
        throw new Error("YouTube is not connected: ask the user to connect it in Settings");
      }
      const session = addSession(view, true);
      session.agent = true;
      try {
        await nextTick();
        await screenOf(session)!.batch.add(files);
      } catch (error) {
        removeSession(session);
        throw error;
      }
      await nextTick();
      return state(session);
    },

    update_batch: async ({ batch_id, ...update }: BatchUpdate & { batch_id: number }) => {
      const { session, screen } = find(batch_id);
      if (session.state !== "draft") throw new Error(`This batch is ${session.state}: it can no longer be changed`);
      await screen.batch.update(update);
      await nextTick();
      return state(session);
    },

    get_batch: ({ batch_id }: { batch_id: number }) => state(find(batch_id).session),

    update_preferences: async (changes: Partial<AppPreferences>) => {
      const { preferences, loadPreferences, updatePreferences } = usePreferences();
      await loadPreferences();
      await updatePreferences(changes);
      if (preferences.value.error) throw new Error(preferences.value.error);
      return preferences.value.preferences;
    },
  };

  const answer = async ({ id, method, params }: { id: number; method: string; params: unknown }) => {
    try {
      const handler = handlers[method];
      if (!handler) throw new Error(`Unknown request: ${method}`);
      await invoke("mcp_reply", { id, result: await handler(params), error: null });
    } catch (error) {
      await invoke("mcp_reply", { id, result: null, error: error instanceof Error ? error.message : String(error) });
    }
  };

  let unlisten: UnlistenFn | undefined;
  onMounted(async () => {
    unlisten = await listen<Parameters<typeof answer>[0]>("mcp-request", (event) => void answer(event.payload));
  });
  onUnmounted(() => unlisten?.());
}
