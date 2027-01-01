import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fakeBackend } from "../test/tauri";

let backend: ReturnType<typeof fakeBackend>;

// The composable keeps module-level state, so each test loads a fresh copy.
const load = async () => (await import("./usePreferences")).usePreferences();

beforeEach(() => vi.resetModules());
afterEach(() => backend.reset());

describe("usePreferences", () => {
  it("replaces invalid stored values with safe defaults", async () => {
    backend = fakeBackend({
      get_app_preferences: () => ({
        default_image_style: "nope",
        default_fit_mode: "nope",
        default_privacy_status: "nope",
      }),
    });
    const { preferences, loadPreferences } = await load();
    await loadPreferences();

    expect(preferences.value.preferences).toMatchObject({
      default_image_style: "automatic",
      default_fit_mode: "contain",
      default_privacy_status: "private",
    });
    expect(preferences.value.preferences?.description_template_blocks?.length).toBeGreaterThan(0);
  });

  it("merges a patch into the stored preferences", async () => {
    backend = fakeBackend();
    const { preferences, loadPreferences, updatePreferences } = await load();
    await loadPreferences();
    await updatePreferences({ default_category_id: "22" });

    expect(backend.called("set_app_preferences").slice(-1)[0].prefs.default_category_id).toBe("22");
    expect(preferences.value.preferences?.description_template_blocks).toHaveLength(1);
  });

  it("keeps both of two changes made at the same time", async () => {
    backend = fakeBackend();
    const { loadPreferences, updatePreferences } = await load();
    await loadPreferences();
    await Promise.all([updatePreferences({ default_category_id: "22" }), updatePreferences({ default_playlist_id: "PL1" })]);

    expect(backend.called("set_app_preferences").slice(-1)[0].prefs).toMatchObject({
      default_category_id: "22",
      default_playlist_id: "PL1",
    });
  });

  it("keeps an emptied description template, and takes back a change that was not saved", async () => {
    backend = fakeBackend({
      get_app_preferences: () => ({ description_template_blocks: [], default_category_id: "10" }),
      set_app_preferences: () => {
        throw new Error("disk full");
      },
    });
    const { preferences, updatePreferences } = await load();
    await updatePreferences({ default_category_id: "22" });

    expect(preferences.value.preferences).toEqual({ description_template_blocks: [], default_category_id: "10" });
    expect(preferences.value.error).toContain("disk full");
  });
});
