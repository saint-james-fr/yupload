import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App.vue";
import { uploadJobs } from "./composables/useUploadJobs";
import { fakeBackend } from "./test/tauri";
import UnifiedUploadPage from "./views/UnifiedUploadPage.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
  uploadJobs.clear();
});

const button = (text: string) => wrapper.findAll("button").find((b) => b.text().includes(text))!;
const page = () => wrapper.findComponent(UnifiedUploadPage);

async function click(text: string) {
  await button(text).trigger("click");
  await flushPromises();
}

/** Opens "create and upload", marks a run as going, then goes back to the menu. */
async function leaveARunningUpload() {
  backend = fakeBackend();
  wrapper = mount(App);
  await flushPromises();
  await click("Create Videos & Upload to YouTube");
  const view = page().vm as any;
  view.audioTracks = [{ path: "/a/a.wav", name: "a.wav", metadata: null }];
  view.isProcessing = true;
  await flushPromises();
  await click("Back to Menu");
  return view;
}

describe("an upload that outlives its screen", () => {
  it("keeps running, shows on the menu and can be opened again", async () => {
    const view = await leaveARunningUpload();

    expect(wrapper.text()).toContain("Upload in progress");
    expect(backend.called("cancel_operation")).toEqual([]);
    await click("Show");

    expect((page().vm as any).$.uid).toBe(view.$.uid);
  });

  it("does not let another run start meanwhile", async () => {
    await leaveARunningUpload();

    await click("Audio Tools");
    await click("Upload Existing Videos");

    expect(wrapper.text()).toContain("Upload in progress");
  });

  it("does not pull the user back when it ends, and is dropped once seen", async () => {
    const view = await leaveARunningUpload();
    await click("History");

    view.isProcessing = false;
    view.$emit("navigate", "success", { from: "unified-upload", title: "Upload complete", summary: "1" });
    await flushPromises();
    expect(wrapper.text()).toContain("Videos you've uploaded");
    await click("Back to Menu");
    expect(wrapper.text()).toContain("Upload finished");

    await click("Show");
    expect((page().vm as any).$.uid).toBe(view.$.uid);
    await click("Back to Menu");

    expect(wrapper.text()).not.toContain("Upload finished");
    await click("Create Videos & Upload to YouTube");
    expect((page().vm as any).$.uid).not.toBe(view.$.uid);
  });

  it("forgets a run whose success page was shown, even if it is still tidying up", async () => {
    backend = fakeBackend();
    wrapper = mount(App);
    await flushPromises();
    await click("Create Videos & Upload to YouTube");
    const view = page().vm as any;
    view.isProcessing = true;
    await flushPromises();

    // The result is announced just before the run clears its flag.
    view.$emit("navigate", "success", { from: "unified-upload", title: "Upload complete", summary: "1" });
    view.isProcessing = false;
    await flushPromises();
    await click("Back to home");

    expect(wrapper.text()).not.toContain("Upload finished");
    expect(wrapper.text()).not.toContain("Upload in progress");
  });
});
