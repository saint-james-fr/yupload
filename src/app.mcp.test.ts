import { emit } from "@tauri-apps/api/event";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import App from "./App.vue";
import DiscogsSearchResults from "./components/DiscogsSearchResults.vue";
import { usePreferences } from "./composables/usePreferences";
import { sessions } from "./composables/useUploadJobs";
import { fakeBackend } from "./test/tauri";
import UnifiedUploadPage from "./views/UnifiedUploadPage.vue";
import VideoUpload from "./views/VideoUpload.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
  sessions.splice(0);
});

const FILES = ["/rips/1.wav", "/rips/2.wav"];
const RELEASE = { id: 7, title: "Demo EP", artists: [{ name: "Demo Artist" }], labels: [], genres: ["Electronic"], styles: [], uri: null };
let lastId = 0;

async function open(handlers: Parameters<typeof fakeBackend>[0] = {}) {
  backend = fakeBackend({
    get_audio_metadata: () => ({ artist: null, title: null, album: "Night Drive", image_data_url: null }),
    get_discogs_release: () => RELEASE,
    generate_image_preview: () => "data:,",
    ...handlers,
  });
  wrapper = mount(App, { attachTo: document.body });
  await flushPromises();
}

/** What the server would send, and the reply it would get. */
async function ask(method: string, params: unknown = {}) {
  const id = ++lastId;
  await emit("mcp-request", { id, method, params });
  for (let i = 0; i < 20; i++) {
    await flushPromises();
    const reply = backend.called("mcp_reply").find((r) => r.id === id);
    if (reply) return reply as { result: any; error: string | null };
  }
  throw new Error(`no reply to ${method}`);
}

describe("batches driven by an agent", () => {
  it("prepares a batch with the user's defaults, without pulling the user away", async () => {
    await open();

    const { result } = await ask("create_batch", { files: FILES });

    expect(result.state).toBe("draft");
    expect(result.tracks.map((t: any) => [t.title, t.errors])).toEqual([["1", ["No image"]], ["2", ["No image"]]]);
    expect(wrapper.text()).toContain("Batch from an agent: not started");
    expect((await ask("list_batches")).result).toEqual([{ batch_id: result.batch_id, kind: "audio", state: "draft", agent: true }]);
  });

  it("fills a release, an image and a schedule, and shows them on screen", async () => {
    await open();
    const { batch_id } = (await ask("create_batch", { files: FILES })).result;

    const { result, error } = await ask("update_batch", {
      batch_id,
      discogs_release_id: 7,
      image: { image_path: "/img/cover.jpg" },
      publish_at: "2099-01-02T10:00:00Z",
    });

    expect(error).toBeNull();
    for (const track of result.tracks) {
      expect(track).toMatchObject({ discogs_release_id: 7, description: "Artists: Demo Artist", privacy: "private", errors: [] });
      expect(track.tags).toContain("Electronic");
      expect(track.image.source).toBe("/img/cover.jpg");
      expect(track.publish_at).toMatch(/^2099-01-0\dT\d\d:\d\d$/);
    }
    await ask("update_batch", { batch_id, tracks: [FILES[1]], title: "Second", description: "Only this one" });
    const after = (await ask("get_batch", { batch_id })).result.tracks;
    expect(after.map((t: any) => t.description)).toEqual(["Artists: Demo Artist", "Only this one"]);
    expect(after[1].title).toBe("Second");
  });

  it("refuses what it cannot do, and changes nothing", async () => {
    await open();
    const { batch_id } = (await ask("create_batch", { files: FILES })).result;

    expect((await ask("update_batch", { batch_id, title: "Both" })).error).toContain("exactly one track");
    expect((await ask("update_batch", { batch_id, description: "x", publish_at: "2001-01-01" })).error).toContain("future");
    expect((await ask("update_batch", { batch_id, tracks: ["/etc/passwd"], description: "x" })).error).toContain("Not in this batch");
    expect((await ask("get_batch", { batch_id })).result.tracks[0].description).toBe("");
    expect((await ask("create_batch", { files: ["/a.wav", "/b.mp4"] })).error).toContain("not both");
    expect((await ask("get_batch", { batch_id: 999 })).error).toContain("No such batch");
  });

  it("prepares existing videos too", async () => {
    await open();

    const created = (await ask("create_batch", { files: ["/v/clip.mp4"] })).result;
    const { result } = await ask("update_batch", { batch_id: created.batch_id, description: "A clip" });

    expect(result).toMatchObject({ kind: "video", tracks: [{ title: "clip", description: "A clip" }] });
  });

  it("does not open a screen while YouTube is signed out", async () => {
    await open({ check_youtube_auth: () => false });

    expect((await ask("create_batch", { files: FILES })).error).toContain("not connected");
    expect(sessions).toHaveLength(0);
  });
});

describe("publishing by an agent", () => {
  let status = { enabled: true, publishing: "" };
  const mcp = (publishing: string) => ({
    get_mcp_status: () => (status.publishing ||= publishing, status),
    get_temp_dir: () => "/tmp/yupload",
    create_bulk_videos: () => new Promise(() => {}),
  });

  beforeEach(() => {
    status = { enabled: true, publishing: "" };
  });

  async function ready(publishing: string, update: object = {}) {
    await open(mcp(publishing));
    const { batch_id } = (await ask("create_batch", { files: FILES })).result;
    await ask("update_batch", { batch_id, image: { image_path: "/img/cover.jpg" }, ...update });
    return batch_id as number;
  }
  const started = () => backend.called("create_bulk_videos").length;
  const button = (text: string) => wrapper.findAll("button").find((b) => b.text() === text);

  it("asks the user by default, and starts only once they agree", async () => {
    const batch_id = await ready("ask");

    const { result } = await ask("start_batch", { batch_id });

    expect(result).toMatchObject({ state: "draft", awaiting_approval: true });
    expect(started()).toBe(0);
    expect(wrapper.text()).toContain("An agent asks to publish: check it");
    await button("Publish")!.trigger("click");
    await flushPromises();
    expect(started()).toBe(1);
    expect((await ask("get_batch", { batch_id })).result.state).toBe("running");
    expect((await ask("update_batch", { batch_id, description: "late" })).error).toContain("can no longer be changed");
  });

  it("asks again after a change, and takes no for an answer", async () => {
    const batch_id = await ready("ask");
    await ask("start_batch", { batch_id });

    expect((await ask("update_batch", { batch_id, description: "New" })).result.awaiting_approval).toBe(false);
    await ask("start_batch", { batch_id });
    await button("Decline")!.trigger("click");

    expect((await ask("get_batch", { batch_id })).result.awaiting_approval).toBe(false);
    expect(started()).toBe(0);
  });

  it("starts private videos only when limited to private", async () => {
    const batch_id = await ready("private", { privacy: "public" });

    expect((await ask("start_batch", { batch_id })).error).toContain("only lets agents publish private");
    await ask("update_batch", { batch_id, publish_at: "2099-01-01T10:00:00Z" });
    expect((await ask("start_batch", { batch_id })).error).toContain("no schedule");
    expect(started()).toBe(0);

    await ask("update_batch", { batch_id, privacy: "private", publish_at: "" });
    expect((await ask("start_batch", { batch_id })).result.state).toBe("running");
  });

  it("never starts a batch the user prepared without their approval", async () => {
    await open(mcp("allowed"));
    await wrapper.findAll("button").find((b) => b.text().includes("Upload Existing Videos"))!.trigger("click");
    await flushPromises();
    await (wrapper.findComponent(VideoUpload).vm as any).flow.addVideos(["/v/mine.mp4"]);
    await flushPromises();
    const [batch] = (await ask("list_batches")).result;
    expect(batch.agent).toBe(false);

    expect((await ask("start_batch", { batch_id: batch.batch_id })).result.awaiting_approval).toBe(true);
    expect(backend.called("upload_bulk_videos_to_youtube")).toHaveLength(0);
  });

  it("starts nothing once the agent has been told that its request timed out", async () => {
    const batch_id = await ready("allowed");
    const id = ++lastId;
    await emit("mcp-request", { id, method: "start_batch", params: { batch_id }, deadline: Date.now() - 1 });
    await flushPromises();
    expect(backend.called("mcp_reply").find((r) => r.id === id)!.error).toContain("too late");
    expect(started()).toBe(0);
  });

  it("asks the user after all when agents lose the right to publish while a batch waits", async () => {
    await ready("allowed").then((batch_id) => ask("start_batch", { batch_id }));
    const waiting = (await ask("create_batch", { files: ["/v/clip.mp4"] })).result.batch_id;
    expect((await ask("start_batch", { batch_id: waiting })).result.state).toBe("queued");

    status.publishing = "ask";
    sessions.find((s) => s.state === "running")!.state = "done";
    await flushPromises();
    expect((await ask("get_batch", { batch_id: waiting })).result).toMatchObject({ state: "draft", awaiting_approval: true });
    expect(backend.called("upload_bulk_videos_to_youtube")).toHaveLength(0);
  });

  it("does not start a batch that is missing something", async () => {
    await open(mcp("allowed"));
    const { batch_id } = (await ask("create_batch", { files: FILES })).result;

    expect((await ask("start_batch", { batch_id })).error).toContain("Not ready");
    expect(started()).toBe(0);
  });

  it("cancels a run, and discards a batch that never started", async () => {
    const batch_id = await ready("allowed");
    await ask("start_batch", { batch_id });

    await ask("cancel_batch", { batch_id });

    expect(backend.called("cancel_operation").map((c) => c.operationType)).toContain("youtube_upload");
    const other = (await ask("create_batch", { files: FILES })).result.batch_id;
    expect((await ask("cancel_batch", { batch_id: other })).result).toEqual({ batch_id: other, discarded: true });
  });
});

describe("the same batch, prepared by an agent or by hand", () => {
  const PLAYLISTS = [{ id: "PL1", title: "Demo playlist" }];
  const FIELDS = { category_id: "24", playlist_id: "PL1", made_for_kids: true, tags: ["dub", "demo"] };
  const block = { id: "a", type: "tag", enabled: true, tagKey: "artist" };
  const BASIC = "Artists: Demo Artist\nRelease: Demo EP\nGenres: Electronic\nDiscogs: https://www.discogs.com/release/7";
  const TEMPLATES: Array<[string, object[], string]> = [
    ["the user's template", [block], "Artists: Demo Artist"],
    ["every block turned off", [{ ...block, enabled: false }], BASIC],
  ];
  let picked: string | string[];

  /** Opens the app and returns what reaches the encoder and YouTube once `prepare` has started a batch. */
  async function requestsOf(template: any, prepare: () => Promise<void>) {
    await open({
      get_mcp_status: () => ({ publishing: "allowed" }),
      get_temp_dir: () => "/tmp/yupload",
      check_discogs_auth: () => true,
      list_youtube_playlists: () => PLAYLISTS,
      "plugin:dialog|open": () => picked,
      create_bulk_videos: () => new Promise(() => {}),
      upload_bulk_videos_to_youtube: () => ({ successful: [], failed: [] }),
    });
    // Preferences are loaded once for the whole file: change them like Settings does.
    await usePreferences().updatePreferences({ description_template_blocks: template });
    await prepare();
    await flushPromises();
    for (const index of backend.called("create_bulk_videos").length ? FILES.keys() : []) {
      await emit("video-progress-complete", { index, success: true, output_file: `/tmp/yupload/${index}.mp4` });
    }
    await flushPromises();
    const requests = ["create_bulk_videos", "upload_bulk_videos_to_youtube"].map((cmd) =>
      backend.called(cmd).map((args) => args.request),
    );
    wrapper.unmount();
    backend.reset();
    sessions.splice(0);
    return requests;
  }

  async function byAgent(files: string[], update: object, firstTitle: string) {
    const { batch_id } = (await ask("create_batch", { files })).result;
    for (const change of [update, { tracks: [files[0]], title: firstTitle }]) {
      expect((await ask("update_batch", { batch_id, ...change })).error).toBeNull();
    }
    expect((await ask("start_batch", { batch_id })).error).toBeNull();
  }

  const click = async (text: string) => {
    await wrapper.findAll("button").find((b) => b.text().includes(text))!.trigger("click");
    await flushPromises();
  };
  const set = async (selector: string, value: unknown) => {
    await wrapper.find(selector).setValue(value);
    await flushPromises();
  };

  /** Fills the metadata form the way a user does. */
  async function fillForm() {
    wrapper.findComponent(DiscogsSearchResults).vm.$emit("select", { id: 7 });
    await flushPromises();
    for (const remove of wrapper.findAll("span.bg-secondary button")) await remove.trigger("click");
    for (const tag of FIELDS.tags) {
      await set('input[placeholder^="Add tag"]', tag);
      await wrapper.find('input[placeholder^="Add tag"]').trigger("keyup.enter");
    }
    for (const value of [FIELDS.category_id, FIELDS.playlist_id]) {
      const select = wrapper.findAll("select").find((s) => s.find(`option[value="${value}"]`).exists())!;
      await select.setValue(value);
      await flushPromises();
    }
    await set("#madeForKids", FIELDS.made_for_kids);
    await click("Private");
    await set('input[type="datetime-local"]', "2099-01-02T10:00");
  }
  const publish_at = new Date("2099-01-02T10:00").toISOString();

  it.each(TEMPLATES)("sends the same requests for audio files, with %s", async (_, template, description) => {
    const agent = await requestsOf(template, () =>
      byAgent(FILES, { discogs_release_id: 7, ...FIELDS, publish_at, image: { image_path: "/img/cover.jpg" } }, "First"),
    );
    const hand = await requestsOf(template, async () => {
      await click("Create Videos & Upload to YouTube");
      const page = wrapper.findComponent(UnifiedUploadPage).vm as any;
      picked = FILES;
      await page.selectAudioFiles();
      await flushPromises();
      await wrapper.find('[data-testid="release-header"] button').trigger("click");
      picked = "/img/cover.jpg";
      await page.selectImageFile();
      page.currentStep = "metadata";
      await flushPromises();
      await fillForm();
      page.selectAudioTrack(0);
      await flushPromises();
      await set('input[placeholder^="Enter video title"]', "First");
      page.currentStep = "options";
      await flushPromises();
      void page.handleCreateAndUpload();
    });

    expect(hand[1].flatMap((r) => r.videos)).toHaveLength(2);
    expect(hand[1][0].videos[0]).toMatchObject({ title: "First", description, tags: FIELDS.tags, publish_at, playlist_id: "PL1" });
    expect(agent).toEqual(hand);
  });

  it.each(TEMPLATES)("sends the same request for existing videos, with %s", async (_, template, description) => {
    const agent = await requestsOf(template, () =>
      byAgent(["/v/clip.mp4"], { discogs_release_id: 7, ...FIELDS, publish_at }, "First"),
    );
    const hand = await requestsOf(template, async () => {
      await click("Upload Existing Videos");
      const page = wrapper.findComponent(VideoUpload).vm as any;
      picked = ["/v/clip.mp4"];
      await page.selectVideos();
      await flushPromises();
      await fillForm();
      await set('input[placeholder^="Enter video title"]', "First");
      void page.start();
    });

    expect(hand[1][0].videos).toHaveLength(1);
    expect(hand[1][0].videos[0]).toMatchObject({ title: "First", description, tags: FIELDS.tags, publish_at, playlist_id: "PL1" });
    expect(agent).toEqual(hand);
  });
});
