import { emit } from "@tauri-apps/api/event";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App.vue";
import { sessions } from "./composables/useUploadJobs";
import { fakeBackend } from "./test/tauri";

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
    expect((await ask("list_batches")).result).toEqual([{ batch_id: result.batch_id, kind: "audio", state: "draft" }]);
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
  const mcp = (publishing: string) => ({
    get_mcp_status: () => ({ publishing }),
    get_temp_dir: () => "/tmp/yupload",
    create_bulk_videos: () => new Promise(() => {}),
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

  it("lets an agent choose public or private when starting", async () => {
    const batch_id = await ready("allowed");
    const { result } = await ask("start_batch", { batch_id, public: true });

    expect(result.state).toBe("running");
    expect(result.tracks.every((t: any) => t.privacy === "public" && t.publish_at === null)).toBe(true);
    expect(started()).toBe(1);
  });

  it("keeps a batch private when the agent asks for non-public", async () => {
    const batch_id = await ready("allowed", { privacy: "public" });
    const { result } = await ask("start_batch", { batch_id, public: false });

    expect(result.state).toBe("running");
    expect(result.tracks.every((t: any) => t.privacy === "private" && t.publish_at === null)).toBe(true);
  });

  it("asks for approval before publishing publicly, and clears any schedule", async () => {
    const batch_id = await ready("ask", { publish_at: "2099-01-01T10:00:00Z" });
    const { result } = await ask("start_batch", { batch_id, public: true });

    expect(result).toMatchObject({ state: "draft", awaiting_approval: true });
    expect(result.tracks.every((t: any) => t.privacy === "public" && t.publish_at === null)).toBe(true);
    expect(started()).toBe(0);
  });

  it("refuses public under private only without changing the tracks", async () => {
    const batch_id = await ready("private", { privacy: "private" });
    const before = (await ask("get_batch", { batch_id })).result.tracks.map((t: any) => t.privacy);
    const { error } = await ask("start_batch", { batch_id, public: true });

    expect(error).toContain("only lets agents publish private");
    expect(error).toContain("Settings");
    expect((await ask("get_batch", { batch_id })).result.tracks.map((t: any) => t.privacy)).toEqual(before);
    expect(started()).toBe(0);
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
