/** Answers the requests of the MCP server that need the screens. */
import { nextTick, onMounted, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { BatchController, BatchUpdate } from "../lib/mcp/batch";
import type { UploadHistoryEntry } from "../types";
import { useNotifications } from "./useNotifications";
import { usePreferences, type AppPreferences } from "./usePreferences";
import { refreshStatuses } from "./useUploadHistory";
import { AUDIO_EXTENSIONS, VIDEO_EXTENSIONS, hasExtension } from "../lib/constants";
import { addSession, removeSession, sessions, toDraft, type UploadSession, type UploadView } from "./useUploadJobs";

type Screen = { batch: BatchController; start: () => Promise<void> };

type McpStatus = { enabled: boolean; publishing: "ask" | "private" | "allowed" };
export const mcpStatus = () => invoke<McpStatus>("get_mcp_status");

/** What the publishing setting refuses an agent that starts this batch by itself, if anything. */
export const refusedAlone = (publishing: McpStatus["publishing"], { tracks }: ReturnType<BatchController["read"]>) =>
  publishing === "private" && tracks.some((t) => !["private", "draft"].includes(t.privacy as string) || t.publish_at)
    ? "The user only lets agents publish private videos, with no schedule"
    : null;

export function useMcpBridge(screens: Map<number, unknown>) {
  const screenOf = (session: UploadSession) => screens.get(session.id) as Screen | undefined;

  const find = (id: number) => {
    const session = sessions.find((s) => s.id === id);
    const screen = session && screenOf(session);
    if (!session || !screen) {
      // A finished batch goes once the user has seen it: the agent must not take that for a failure.
      throw new Error("No such batch: it is over and closed, or was discarded. Look in get_history before you publish anything again.");
    }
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
  const start = async (batch_id: number, deadline?: number) => {
    const { publishing } = await mcpStatus();
    const { session, screen } = find(batch_id);
    if (session.state !== "draft") throw new Error(`This batch is already ${session.state}`);
    const batch = screen.batch.read();
    const unready = batch.tracks.filter((t) => !String(t.title).trim() || (t.errors as string[]).length);
    if (!batch.tracks.length || unready.length) {
      throw new Error(`Not ready: ${unready.map((t) => t.path).join(", ") || "no tracks"}. See get_batch.`);
    }
    // The agent was already told that it failed: it may ask again, or give up.
    if (deadline && Date.now() > deadline) throw new Error("This request came too late: nothing was started");
    // A batch the user prepared is theirs to publish, whatever the setting.
    if (publishing === "ask" || !session.agent) {
      session.approval = true;
      void useNotifications().notify("Yupload", "An agent asks to publish a batch. Check it in the app.");
      return state(session);
    }
    const refused = refusedAlone(publishing, batch);
    if (refused) throw new Error(refused);
    session.unattended = true;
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

  const handlers: Record<string, (params: any, deadline?: number) => unknown> = {
    list_batches: () =>
      sessions
        .filter((s) => s.filled)
        .map((s) => ({ batch_id: s.id, kind: s.view === "upload" ? "video" : "audio", state: s.state, agent: !!s.agent })),

    create_batch: async ({ files }: { files: string[] }) => {
      const view: UploadView | null = !files.length
        ? null
        : files.every((f) => hasExtension(f, AUDIO_EXTENSIONS))
          ? "unified-upload"
          : files.every((f) => hasExtension(f, VIDEO_EXTENSIONS))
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
        const mustBeOpen = () => {
          if (session.state !== "draft") throw new Error(`This batch is ${session.state}: it can no longer be changed`);
        };
        mustBeOpen();
        // The user approves what they see: after a change, ask again.
        session.approval = false;
        await screen.batch.update(update, mustBeOpen);
        await nextTick();
        return state(session);
      }),

    start_batch: ({ batch_id }: { batch_id: number }, deadline) => inTurn(() => start(batch_id, deadline)),

    cancel_batch: async ({ batch_id, track }: { batch_id: number; track?: string | null }) => {
      const { session, screen } = find(batch_id);
      if (session.state === "running") await screen.batch.cancel(track);
      else if (track) throw new Error("Only a running batch has tracks to cancel");
      else if (session.approval || session.state === "queued") {
        toDraft(session);
      } else if (session.state === "draft" && session.agent) {
        removeSession(session);
        return { batch_id, discarded: true };
      } else throw new Error(session.state === "done" ? "This batch is over" : "The user prepared this batch: they discard it");
      await nextTick();
      return state(session);
    },

    sync_history: async () => {
      const uploads = await invoke<UploadHistoryEntry[]>("get_upload_history");
      return refreshStatuses(uploads.filter((u) => u.processingStatus !== "deleted").map((u) => u.youtubeVideoId));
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

  /** `deadline`: when the server stops waiting for the answer, in Unix milliseconds. */
  const answer = async ({ id, method, params, deadline }: { id: number; method: string; params: unknown; deadline?: number }) => {
    try {
      const handler = handlers[method];
      if (!handler) throw new Error(`Unknown request: ${method}`);
      await invoke("mcp_reply", { id, result: await handler(params, deadline), error: null });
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
