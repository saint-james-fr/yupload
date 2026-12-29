import { mount } from "@vue/test-utils";
import { describe, expect, it, vi } from "vitest";
import PipelineProgress from "./PipelineProgress.vue";

describe("cancelling from the progress list", () => {
  it("offers to cancel an upload that has started", async () => {
    const onCancelItem = vi.fn();
    const wrapper = mount(PipelineProgress, {
      props: {
        title: "Uploading",
        phases: [{ id: "upload", label: "Upload", status: "active" }],
        itemsByPhase: { upload: [{ id: 0, name: "Night Drive", status: "active", message: "Uploading… 42%" }] },
        showItemProgress: true,
        onCancelItem,
      },
    });

    expect(wrapper.text()).toContain("Uploading… 42%");
    await wrapper.find("button").trigger("click");

    expect(onCancelItem).toHaveBeenCalledWith("upload", 0);
  });
});
