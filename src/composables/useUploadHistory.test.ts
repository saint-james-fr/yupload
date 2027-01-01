import { afterEach, describe, expect, it } from "vitest";
import { deferred, fakeBackend } from "../test/tauri";
import { addToHistory, refreshStatuses } from "./useUploadHistory";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

const entry = (youtubeVideoId: string) => ({ id: youtubeVideoId, youtubeVideoId }) as any;

/** A history that is really stored, so that a lost entry shows. */
const store = (initial: any[]) => {
  let stored = initial;
  return {
    ids: () => stored.map((u) => u.id),
    handlers: {
      get_upload_history: () => structuredClone(stored),
      save_upload_history: ({ uploads }: any) => void (stored = structuredClone(uploads)),
    },
  };
};

describe("useUploadHistory", () => {
  it("appends new entries after the stored ones", async () => {
    backend = fakeBackend({ get_upload_history: () => [{ id: "old" }] });
    await addToHistory([{ id: "new" } as any]);

    expect(backend.called("save_upload_history")[0].uploads.map((u: any) => u.id)).toEqual(["old", "new"]);
  });

  it("records a video once, and two uploads that end together both stay", async () => {
    const history = store([entry("a")]);
    backend = fakeBackend(history.handlers);
    await Promise.all([addToHistory([entry("a"), entry("b")]), addToHistory([entry("c")])]);

    expect(history.ids()).toEqual(["a", "b", "c"]);
  });

  it("does not erase an upload recorded while YouTube was being asked", async () => {
    const history = store([entry("a")]);
    const answer = deferred<any>();
    backend = fakeBackend({ ...history.handlers, check_video_processing_statuses: () => answer.promise });
    const refresh = refreshStatuses(["a"]);
    await addToHistory([entry("b")]);
    answer.resolve([{ video_id: "a", status: "processed", checked_at: "now" }]);

    expect((await refresh).map((u) => [u.id, u.processingStatus])).toEqual([["a", "processed"], ["b", undefined]]);
    expect(history.ids()).toEqual(["a", "b"]);
  });

  it("reports a history that could not be saved", async () => {
    backend = fakeBackend({
      save_upload_history: () => {
        throw new Error("disk full");
      },
    });
    await expect(addToHistory([entry("a")])).rejects.toThrow("disk full");
  });
});
