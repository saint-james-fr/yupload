import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { fakeBackend } from "../test/tauri";
import UploadHistory from "./UploadHistory.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

const entry = (videoId: string, processingStatus: string) => ({
  id: videoId,
  title: `Track ${videoId}`,
  youtubeVideoId: videoId,
  youtubeUrl: `https://youtu.be/${videoId}`,
  uploadedAt: "2026-01-01T00:00:00Z",
  processingStatus,
});

async function open(check: (args: { videoIds: string[] }) => unknown) {
  backend = fakeBackend({
    get_upload_history: () => [entry("kept", "processed"), entry("gone", "processed"), entry("old", "deleted")],
    check_video_processing_statuses: check,
  });
  wrapper = mount(UploadHistory);
  await settle();
}

const syncButton = () => wrapper.findAll("button").find((b) => b.text() === "Sync Status");

/** Waits for the sync in progress: its spinner stays at least 300 ms, longer on a busy machine. */
async function settle() {
  await flushPromises();
  await vi.waitFor(() => expect(syncButton()).toBeTruthy(), { timeout: 5000 });
  await flushPromises();
}

async function sync() {
  await syncButton()!.trigger("click");
  await settle();
}

const rows = () => wrapper.findAll("tbody tr");
const links = () => wrapper.findAll('button[aria-label="View on YouTube"]');

describe("upload history sync", () => {
  it("re-checks finished videos and marks the ones deleted on YouTube", async () => {
    await open(({ videoIds }) =>
      videoIds.map((video_id) => ({
        video_id,
        status: video_id === "gone" ? "deleted" : "processed",
        checked_at: "2026-01-02T00:00:00Z",
      })),
    );
    expect(backend.called("check_video_processing_statuses")).toEqual([]);

    await sync();

    expect(backend.called("check_video_processing_statuses")).toEqual([{ videoIds: ["kept", "gone"] }]);
    expect(rows()).toHaveLength(3);
    expect(rows()[1].text()).toContain("Deleted on YouTube");
    expect(links()).toHaveLength(1);
  });

  it("keeps the history as it was when YouTube cannot be reached", async () => {
    await open(() => {
      throw "videos.list failed (HTTP 403): quota";
    });

    await sync();

    expect(rows()).toHaveLength(3);
    expect(rows()[1].text()).toContain("Ready");
    expect(wrapper.text()).toContain("HTTP 403");
  });
});
