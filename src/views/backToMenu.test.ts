import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import BottomNavigation from "../components/ui/BottomNavigation.vue";
import UnifiedUploadPage from "./UnifiedUploadPage.vue";
import VideoUpload from "./VideoUpload.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
  document.body.innerHTML = "";
});

/** Mounts a view with one file loaded, so that it shows its working layout. */
async function mountView(view: any) {
  backend = fakeBackend();
  wrapper = mount(view, { attachTo: document.body });
  await flushPromises();
  if (view === VideoUpload) {
    wrapper.vm.flow.videos.value = [{ videoPath: "/v/a.mp4", title: "a", description: "", tags: [] }];
  } else {
    wrapper.vm.audioTracks = [{ path: "/a/a.wav", name: "a.wav", metadata: null }];
  }
  await flushPromises();
  return wrapper;
}

const clickBottomBack = async () => {
  await wrapper.findComponent(BottomNavigation).find("button").trigger("click");
};

describe("bottom Back to Menu button", () => {
  it("asks for confirmation while videos are being created and uploaded", async () => {
    await mountView(UnifiedUploadPage);
    wrapper.vm.isProcessing = true;
    await clickBottomBack();

    expect(wrapper.emitted("back")).toBeUndefined();
    expect(document.body.textContent).toContain("Cancel Operation?");
  });

  it("asks for confirmation while existing videos are uploading", async () => {
    await mountView(VideoUpload);
    wrapper.vm.flow.isUploading.value = true;
    await clickBottomBack();

    expect(wrapper.emitted("back")).toBeUndefined();
    expect(document.body.textContent).toContain("Cancel Operation?");
  });

  it.each([
    ["create and upload", UnifiedUploadPage],
    ["existing videos", VideoUpload],
  ])("leaves right away when nothing is running (%s)", async (_, view) => {
    await mountView(view);
    await clickBottomBack();

    expect(wrapper.emitted("back")).toHaveLength(1);
  });

  it("leaves right away once an upload has finished", async () => {
    await mountView(VideoUpload);
    wrapper.vm.flow.uploadProgress.value.set(0, { progress: 100, message: "Done", status: "completed" });
    await clickBottomBack();

    expect(wrapper.emitted("back")).toHaveLength(1);
  });
});
