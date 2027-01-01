import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { usePreferences } from "../composables/usePreferences";
import { addSession, sessions } from "../composables/useUploadJobs";
import { fakeBackend } from "../test/tauri";
import Settings from "./Settings.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
beforeEach(() => {
  usePreferences().preferences.value.preferences = null;
});
afterEach(() => {
  wrapper.unmount();
  backend.reset();
  sessions.splice(0);
  vi.restoreAllMocks();
});

async function open(handlers: Parameters<typeof fakeBackend>[0] = {}, tab?: string) {
  backend = fakeBackend({
    list_predefined_backgrounds: () => [],
    list_user_backgrounds: () => [],
    get_mcp_status: () => ({ enabled: false, running: false, url: "", token: null, publishing: "ask", error: null }),
    ...handlers,
  });
  wrapper = mount(Settings, { attachTo: document.body });
  await flushPromises();
  if (tab) await wrapper.findAll('[role="tab"]').find((t) => t.text() === tab)!.trigger("click");
}
const saved = () => backend.called("set_app_preferences").slice(-1)[0]?.prefs;
const button = (text: string) =>
  [...document.querySelectorAll("button")].filter((b) => b.textContent?.trim() === text).pop()!;

describe("settings", () => {
  it("saves the text typed in the description template, and previews it", async () => {
    await open(
      {
        get_app_preferences: () => ({
          description_template_blocks: [
            { id: "a", type: "tag", enabled: true, tagKey: "artist" },
            { id: "b", type: "text", enabled: true, content: "" },
          ],
        }),
      },
      "Upload",
    );

    await wrapper.find("textarea").setValue("Ripped from vinyl");
    await wrapper.find("textarea").trigger("change");
    await flushPromises();

    expect(saved().description_template_blocks[1].content).toBe("Ripped from vinyl");
    expect(wrapper.text()).toContain("Artists: Example Artist\nRipped from vinyl");
  });

  it("leaves an emptied template empty", async () => {
    await open({ get_app_preferences: () => ({ description_template_blocks: [] }) }, "Upload");

    expect(wrapper.text()).toContain("No blocks yet");
    expect(backend.called("set_app_preferences")).toEqual([]);
  });

  it("offers the playlists of the account as the default playlist", async () => {
    await open({ list_youtube_playlists: () => [{ id: "pl-1", title: "Demo rips" }] }, "Upload");

    await wrapper.find('[aria-label="Default playlist"]').setValue("pl-1");
    await flushPromises();
    expect(saved().default_playlist_id).toBe("pl-1");

    const select = wrapper.find<HTMLSelectElement>('[aria-label="Default playlist"]');
    select.element.selectedIndex = 0;
    await select.trigger("change");
    await flushPromises();
    expect(saved().default_playlist_id).toBeNull();
  });

  it("does not clear the data under a running upload", async () => {
    const reload = vi.spyOn(window.location, "reload").mockImplementation(() => {});
    await open();
    const session = addSession("upload", false);
    session.state = "running";

    button("Clear all data").click();
    await flushPromises();
    button("Clear all data").click();
    await flushPromises();
    expect(backend.called("clear_all_data")).toEqual([]);
    expect(document.body.textContent).toContain("An upload is running");

    session.state = "done";
    button("Clear all data").click();
    await flushPromises();
    expect(backend.called("clear_all_data")).toHaveLength(1);
    expect(reload).toHaveBeenCalledOnce();
  });
});
