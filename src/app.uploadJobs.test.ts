import { emit } from "@tauri-apps/api/event";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "./App.vue";
import { sessions } from "./composables/useUploadJobs";
import { deferred, fakeBackend } from "./test/tauri";
import UnifiedUploadPage from "./views/UnifiedUploadPage.vue";
import VideoUpload from "./views/VideoUpload.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
  sessions.splice(0);
  vi.useRealTimers();
});

const CARD = "Create Videos & Upload to YouTube";
const START = "Start after the current upload";

const button = (text: string) => wrapper.findAll("button").find((b) => b.text().includes(text) && b.isVisible())!;
const pages = () => wrapper.findAllComponents(UnifiedUploadPage).map((p) => p.vm as any);
/** Text of the screen the user is on: the other sessions are in the page but hidden. */
const visible = (text: string) => wrapper.findAll("*").some((e) => e.text().includes(text) && e.isVisible());

async function click(text: string) {
  await button(text).trigger("click");
  await flushPromises();
}

/** What the next file dialog returns. */
let picked: unknown;

async function open(handlers: Parameters<typeof fakeBackend>[0] = {}) {
  backend = fakeBackend({
    "plugin:dialog|open": () => picked,
    get_audio_metadata: () => null,
    get_temp_dir: () => "/tmp/yupload",
    generate_image_preview: () => "data:,",
    ...handlers,
  });
  wrapper = mount(App, { attachTo: document.body });
  await flushPromises();
}

/** One track with its image, ready to start. */
async function addTrack(page: any, name: string) {
  picked = [`/a/${name}.wav`];
  await page.selectAudioFiles();
  picked = "/img.jpg";
  await page.selectImageFile();
  page.applyCurrentImageToAllTracks();
  page.currentStep = "options";
  await flushPromises();
}

/** Opens "create and upload", marks a run as going, then goes back to the menu. */
async function leaveARunningUpload(handlers: Parameters<typeof fakeBackend>[0] = {}) {
  await open(handlers);
  await click(CARD);
  const view = pages()[0];
  await addTrack(view, "first");
  view.isProcessing = true;
  await flushPromises();
  await click("Back to Menu");
  return view;
}

/** A second batch, prepared and started while the first one runs. */
async function queueASecondBatch() {
  const creation = deferred<any>();
  const first = await leaveARunningUpload({ create_bulk_videos: () => creation.promise });
  await click(CARD);
  const second = pages()[1];
  await addTrack(second, "second");
  await click(START);
  return { first, second };
}

describe("an upload that outlives its screen", () => {
  it("keeps running, shows on the menu and can be opened again", async () => {
    await leaveARunningUpload();

    expect(wrapper.text()).toContain("Upload in progress");
    expect(backend.called("cancel_operation")).toEqual([]);
    await click("Show");

    expect(pages()).toHaveLength(1);
    expect(pages()[0].audioTracks[0].name).toBe("first.wav");
  });

  it("does not pull the user back when it ends, and is dropped once seen", async () => {
    const view = await leaveARunningUpload();
    await click("History");

    view.isProcessing = false;
    view.$.emit("navigate", "success", { from: "unified-upload", title: "Upload complete", summary: "1" });
    await flushPromises();
    expect(wrapper.text()).toContain("Videos you've uploaded");
    await click("Back to Menu");
    expect(wrapper.text()).toContain("Upload finished");

    await click("Show");
    expect(pages()).toHaveLength(1);
    await click("Back to Menu");

    expect(wrapper.text()).not.toContain("Upload finished");
    expect(pages()).toHaveLength(0);
  });

  it("forgets a run whose success page was shown, even if it is still tidying up", async () => {
    await open();
    await click(CARD);
    const view = pages()[0];
    view.isProcessing = true;
    await flushPromises();

    // The result is announced just before the run clears its flag.
    view.$.emit("navigate", "success", { from: "unified-upload", title: "Upload complete", summary: "1" });
    await flushPromises();
    view.isProcessing = false;
    await flushPromises();
    await click("Back to home");

    expect(wrapper.text()).not.toContain("Upload finished");
    expect(wrapper.text()).not.toContain("Upload in progress");
  });
});

describe("the next batch", () => {
  it("is prepared on its own screen while Audio Tools waits", async () => {
    await leaveARunningUpload();

    await click("Audio Tools");
    expect(wrapper.text()).toContain("Upload in progress");
    await click(CARD);

    expect(pages()).toHaveLength(2);
    expect(pages()[1].audioTracks).toEqual([]);
  });

  it("is kept when left, unless it is still empty", async () => {
    await leaveARunningUpload();
    await click(CARD);
    await click("Back to Menu");
    expect(pages()).toHaveLength(1);

    await click(CARD);
    await addTrack(pages()[1], "second");
    await click("Back to Menu");

    expect(wrapper.text()).toContain("Next batch: not started");
    await click(CARD);
    expect(pages()).toHaveLength(2);
    expect(pages()[1].audioTracks[0].name).toBe("second.wav");
  });

  it("ignores the progress of the run in front of it", async () => {
    await open({
      create_bulk_videos: () => new Promise(() => {}),
      upload_bulk_videos_to_youtube: () => new Promise(() => {}),
    });
    await click(CARD);
    const first = pages()[0];
    await addTrack(first, "first");
    void first.handleCreateAndUpload();
    await flushPromises();
    await click("Back to Menu");
    await click(CARD);
    await addTrack(pages()[1], "second");

    await emit("video-progress-complete", { index: 0, success: true, output_file: "/tmp/yupload/0.mp4" });
    await flushPromises();

    const uploaded = backend.called("upload_bulk_videos_to_youtube").flatMap((a) => a.request.videos);
    expect(uploaded).toHaveLength(1);
  });

  it("waits for the run to end, then starts by itself", async () => {
    const { first, second } = await queueASecondBatch();
    expect(backend.called("create_bulk_videos")).toEqual([]);
    expect(visible("Waiting for the current upload")).toBe(true);

    first.isProcessing = false;
    await flushPromises();

    expect(backend.called("create_bulk_videos")).toHaveLength(1);
    expect(second.isProcessing).toBe(true);
    expect(visible("Waiting for the current upload")).toBe(false);
  });

  it("can be a batch of existing videos", async () => {
    const first = await leaveARunningUpload({ upload_bulk_videos_to_youtube: () => new Promise(() => {}) });
    await click("Upload Existing Videos");
    picked = ["/v/clip.mp4"];
    await (wrapper.findComponent(VideoUpload).vm as any).selectVideos();
    await flushPromises();
    await click(START);
    expect(backend.called("upload_bulk_videos_to_youtube")).toEqual([]);

    first.isProcessing = false;
    await flushPromises();

    expect(backend.called("upload_bulk_videos_to_youtube")).toHaveLength(1);
  });

  it("says so when it cannot start", async () => {
    const { first, second } = await queueASecondBatch();
    second.audioTracks = [];

    first.isProcessing = false;
    await flushPromises();

    expect(backend.called("create_bulk_videos")).toEqual([]);
    expect(visible("It could not start")).toBe(true);
  });

  it("can be taken out of the queue to be edited", async () => {
    const { first } = await queueASecondBatch();
    await click("Edit");

    first.isProcessing = false;
    await flushPromises();

    expect(backend.called("create_bulk_videos")).toEqual([]);
  });

  it("starts after a cancelled run, once that run has wound down", async () => {
    const stopping = deferred<any>();
    let runs = 0;
    await open({
      create_bulk_videos: () => (runs++ ? new Promise(() => {}) : stopping.promise),
    });
    await click(CARD);
    const first = pages()[0];
    await addTrack(first, "first");
    void first.handleCreateAndUpload();
    await flushPromises();
    await click("Back to Menu");
    await click(CARD);
    await addTrack(pages()[1], "second");
    await click(START);

    await first.cancelOperation("videos");
    await flushPromises();
    // The backend is still stopping the first run.
    expect(backend.called("create_bulk_videos")).toHaveLength(1);

    stopping.resolve({ successful: [], failed: [] });
    await flushPromises();

    expect(backend.called("create_bulk_videos")).toHaveLength(2);
    expect(pages()[1].isProcessing).toBe(true);
  });
});
