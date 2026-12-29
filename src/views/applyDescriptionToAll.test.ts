import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import UnifiedUploadPage from "./UnifiedUploadPage.vue";
import VideoUpload from "./VideoUpload.vue";

const EP = { id: 1, title: "Demo EP" };
const OTHER = { id: 2, title: "Other release" };

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

/** Three entries: the first one, selected, is linked to a release; the last one to another. */
function link(entries: any[]) {
  Object.assign(entries[0], { description: "From the EP", discogsRelease: EP, discogsReleaseId: 1 });
  Object.assign(entries[2], { discogsRelease: OTHER, discogsReleaseId: 2 });
}

function expectReleaseFollowsDescription(entries: any[]) {
  expect(entries.map((e) => e.description)).toEqual(["From the EP", "From the EP", "From the EP"]);
  expect(entries.map((e) => e.discogsReleaseId)).toEqual([1, 1, 2]);
  expect(entries.map((e) => e.discogsRelease.title)).toEqual(["Demo EP", "Demo EP", "Other release"]);
}

describe("apply description to all", () => {
  it("links the release on the create and upload screen", async () => {
    backend = fakeBackend({
      get_audio_metadata: () => null,
      "plugin:dialog|open": () => ["/a/1.wav", "/a/2.wav", "/a/3.wav"],
    });
    wrapper = mount(UnifiedUploadPage);
    await flushPromises();
    await wrapper.vm.selectAudioFiles();
    await flushPromises();
    const entries = () => [...wrapper.vm.videoMetadata.values()];
    link(entries());

    wrapper.vm.handleApplyDescriptionToAll();

    expectReleaseFollowsDescription(entries());
  });

  it("links the release on the existing videos screen", async () => {
    backend = fakeBackend({ "plugin:dialog|open": () => ["/v/1.mp4", "/v/2.mp4", "/v/3.mp4"] });
    wrapper = mount(VideoUpload);
    await flushPromises();
    await wrapper.vm.flow.selectVideos();
    await flushPromises();
    link(wrapper.vm.flow.videos.value);

    wrapper.vm.handleApplyDescriptionToAll();

    expectReleaseFollowsDescription(wrapper.vm.flow.videos.value);
  });
});
