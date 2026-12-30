/** Answers the requests of the MCP server that need the screens. */
import { nextTick, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { BatchController, BatchUpdate } from "../lib/mcp/batch";
import type { UploadHistoryEntry } from "../types";
import { useNotifications } from "./useNotifications";
import { usePreferences, type AppPreferences } from "./usePreferences";
import { applyStatuses } from "./useUploadHistory";
import { useVideoProcessingStatus } from "./useVideoProcessingStatus";
import { addSession, removeSession, sessions, type UploadSession, type UploadView } from "./useUploadJobs";

type Screen = { batch: BatchController; start: () => Promise<void> };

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

  // Changing and starting take turns: nothing may change between the check and the start.
  let turn: Promise<unknown> = Promise.resolve();
  const inTurn = <T>(work: () => Promise<T>): Promise<T> => {
    const next = turn.then(work, work);
    turn = next.catch(() => {});
    return next;
  };

  /** The publishing setting is enforced here: the agent cannot read around it. */
  const start = async ({ batch_id, public: makePublic }: { batch_id: number; public?: boolean | null }) => {
    const { publishing } = await invoke<{ publishing: string }>("get_mcp_status");
    const { session, screen } = find(batch_id);
    if (session.state !== "draft") throw new Error(`This batch is already ${session.state}`);
    const { tracks } = screen.batch.read();
    const unready = tracks.filter((t) => !String(t.title).trim() || (t.errors as string[]).length);
    if (!tracks.length || unready.length) {
      throw new Error(`Not ready: ${unready.map((t) => t.path).join(", ") || "no tracks"}. See get_batch.`);
    }
    const privateOnly = publishing === "private";
    const hasNonPrivate =
      makePublic !== false &&
      tracks.some((t) => !["private", "draft"].includes(t.privacy as string) || t.publish_at);
    if (privateOnly && (makePublic === true || hasNonPrivate)) {
      throw new Error(
        "The user only lets agents publish private videos, with no schedule. Ask them to allow public videos in Settings > General > Agent access.",
      );
    }
    if (typeof makePublic === "boolean") {
      await screen.batch.update({ privacy: makePublic ? "public" : "private", publish_at: "" });
      await nextTick();
    }
    if (publishing === "ask") {
      session.approval = true;
      void useNotifications().notify("Yupload", "An agent asks to publish a batch. Check it in the app.");
      return state(session);
    }
    void screen.start();
    await nextTick();
    // The status is read again: a run that could not start leaves the batch as it was.
    if ((session.state as string) === "draft") {
      throw new Error(String(screen.batch.read().error ?? "It could not start: ask the user to look at the app"));
    }
    return state(session);
  };

  const state = (session: UploadSession) => ({
    batch_id: session.id,
    state: session.state,
    awaiting_approval: !!session.approval,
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

    update_batch: ({ batch_id, ...update }: BatchUpdate & { batch_id: number }) =>
      inTurn(async () => {
        const { session, screen } = find(batch_id);
        if (session.state !== "draft") throw new Error(`This batch is ${session.state}: it can no longer be changed`);
        // The user approves what they see: after a change, ask again.
        session.approval = false;
        await screen.batch.update(update);
        await nextTick();
        return state(session);
      }),

    start_batch: ({ batch_id, public: makePublic }: { batch_id: number; public?: boolean | null }) =>
      inTurn(() => start({ batch_id, public: makePublic })),

    cancel_batch: async ({ batch_id, track }: { batch_id: number; track?: string | null }) => {
      const { session, screen } = find(batch_id);
      if (session.state === "running") await screen.batch.cancel(track);
      else if (track) throw new Error("Only a running batch has tracks to cancel");
      else if (session.approval || session.state === "queued") {
        session.approval = false;
        session.state = "draft";
      } else if (session.state === "draft" && session.agent) {
        removeSession(session);
        return { batch_id, discarded: true };
      } else throw new Error(session.state === "done" ? "This batch is over" : "The user prepared this batch: they discard it");
      await nextTick();
      return state(session);
    },

    sync_history: async () => {
      const uploads = await invoke<UploadHistoryEntry[]>("get_upload_history");
      const known = uploads.filter((u) => u.processingStatus !== "deleted");
      if (known.length) {
        applyStatuses(uploads, await useVideoProcessingStatus().checkStatuses(known.map((u) => u.youtubeVideoId)));
        await invoke("save_upload_history", { uploads });
      }
      return uploads;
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
