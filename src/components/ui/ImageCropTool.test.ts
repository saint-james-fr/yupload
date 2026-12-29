import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import ImageCropTool from "./ImageCropTool.vue";

afterEach(() => vi.unstubAllGlobals());

describe("ImageCropTool", () => {
  it("says so when the image cannot be loaded, instead of a blank canvas", async () => {
    vi.stubGlobal(
      "Image",
      class {
        onerror?: (e: unknown) => void;
        set src(_: string) {
          queueMicrotask(() => this.onerror?.(new Event("error")));
        }
      },
    );
    vi.spyOn(console, "error").mockImplementation(() => {});
    const wrapper = mount(ImageCropTool, { props: { imageSrc: "data:,broken", ratio: "1:1", zoom: 1 } });
    await flushPromises();

    expect(wrapper.find('[role="alert"]').text()).toBe("This image could not be loaded.");
    expect(wrapper.emitted("ready")?.slice(-1)[0]).toEqual([false]);
  });
});
