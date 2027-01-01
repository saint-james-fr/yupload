import { afterEach, expect, it } from "vitest";
import type { DescriptionTemplate, DiscogsRelease } from "../types";
import { fakeBackend } from "../test/tauri";
import { useDescriptionTemplate } from "./useDescriptionTemplate";
import { usePreferences } from "./usePreferences";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

it("writes each label and catalogue number once", async () => {
  const blocks = (["label", "catalogNumber"] as const).map((tagKey) => ({
    id: tagKey,
    type: "tag",
    enabled: true,
    tagKey,
  })) as DescriptionTemplate;
  backend = fakeBackend({ get_app_preferences: () => ({ description_template_blocks: blocks }) });
  await usePreferences().loadPreferences();

  // Discogs lists a label once per disc or format, and numbers the names that several labels share.
  const discogsRelease = {
    labels: [
      { name: "First Label", catno: "FL-1" },
      { name: "First Label", catno: "FL-2" },
      { name: "Second Label (3)", catno: "FL-1" },
      { name: "Second Label", catno: null },
    ],
  } as Partial<DiscogsRelease> as DiscogsRelease;

  expect(useDescriptionTemplate().templateDescription({ title: "", discogsRelease })).toBe(
    "Label: First Label, Second Label\nCatalogue Number: FL-1, FL-2",
  );
});
