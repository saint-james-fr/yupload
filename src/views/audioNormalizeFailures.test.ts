import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, expect, it, vi } from "vitest";
import { fakeBackend } from "../test/tauri";
import AudioNormalize from "./AudioNormalize.vue";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => {
  vi.useRealTimers();
  backend.reset();
  document.body.innerHTML = "";
});

it("keeps the files and the failures on screen until the user leaves", async () => {
  backend = fakeBackend({
    normalize_audio_files_standalone: () => ({
      successful: ["/out/good-normalized.wav"],
      failed: [["/in/broken.wav", "Invalid data found when processing input"]],
    }),
  });
  const wrapper = mount(AudioNormalize, { attachTo: document.body });
  await flushPromises();
  const view = wrapper.vm as any;
  view.audioFiles = [
    { path: "/in/good.wav", name: "good.wav" },
    { path: "/in/broken.wav", name: "broken.wav" },
  ];
  view.outputFolder = "/out";
  await flushPromises();

  vi.useFakeTimers();
  await view.normalizeAudio();
  await vi.advanceTimersByTimeAsync(60_000);

  expect(wrapper.text()).toContain("broken.wav: Invalid data found");
  expect(view.audioFiles).toHaveLength(2);
  wrapper.unmount();
});
