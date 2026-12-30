import { describe, expect, it } from "vitest";
import { ref } from "vue";
import type { AudioImagePair } from "../types";
import { useReleaseGroups } from "./useReleaseGroups";

const PATHS = ["/a.wav", "/b.wav", "/c.wav"];
const tags = (album: string | null) => ({ artist: null, title: null, album, image_data_url: null });

function setup() {
  const pairs = ref(new Map<string, AudioImagePair>());
  const metadata = ref(new Map<string, any>());
  for (const path of PATHS) {
    pairs.value.set(path, { audioPath: path, imagePath: null, imageUrl: null, usePrevious: false });
    metadata.value.set(path, {
      discogsRelease: null,
      discogsReleaseId: null,
      description: "",
      tags: [],
      categoryId: "10",
      privacyStatus: "public",
      publishAt: null,
      playlistId: null,
      selfDeclaredMadeForKids: false,
    });
  }
  const releases = useReleaseGroups(pairs, metadata);
  const descriptions = () => PATHS.map((p) => metadata.value.get(p).description);
  return { pairs, metadata, releases, descriptions };
}

describe("useReleaseGroups", () => {
  it("groups tracks sharing an album tag, leaving single and untagged tracks alone", () => {
    const { releases } = setup();

    releases.groupByAlbum([
      { path: "/a.wav", metadata: tags("Night Drive") },
      { path: "/b.wav", metadata: tags("Night Drive ") },
      { path: "/c.wav", metadata: tags("Other") },
    ]);

    expect(releases.groups.value.map((g) => [g.name, g.trackPaths])).toEqual([["Night Drive", ["/a.wav", "/b.wav"]]]);
  });

  it("tells apart two releases of the same name", () => {
    const { releases } = setup();

    releases.group(["/a.wav", "/b.wav"], "Night Drive");
    releases.group(["/c.wav", "/d.wav"], "Night Drive");

    expect(releases.groups.value.map((g) => g.name)).toEqual(["Night Drive", "Night Drive (2)"]);
  });

  it("copies a release value to the tracks that did not change it", () => {
    const { releases, descriptions } = setup();
    releases.group(PATHS);
    const { id } = releases.groups.value[0];
    releases.markChanged("/b.wav", "description");

    releases.setShared(id, "description", { description: "From the EP" });

    expect(descriptions()).toEqual(["From the EP", "", "From the EP"]);
    releases.useShared("/b.wav", "description");
    expect(descriptions()).toEqual(["From the EP", "From the EP", "From the EP"]);
    expect(releases.isChanged("/b.wav", "description")).toBe(false);
  });

  it("keeps what a track already had when it joins, and gives it what it lacked", () => {
    const { releases, metadata, pairs, descriptions } = setup();
    metadata.value.get("/b.wav").description = "First";
    metadata.value.get("/c.wav").description = "Second";
    pairs.value.get("/c.wav")!.imagePath = "/cover.jpg";

    releases.group(PATHS);

    expect(descriptions()).toEqual(["First", "First", "Second"]);
    expect(releases.isChanged("/c.wav", "description")).toBe(true);
    expect(PATHS.map((p) => pairs.value.get(p)!.imagePath)).toEqual(["/cover.jpg", "/cover.jpg", "/cover.jpg"]);
    expect(PATHS.map((p) => pairs.value.get(p)!.audioPath)).toEqual(PATHS);
  });

  it("keeps values when a track leaves, and dissolves a group of one", () => {
    const { releases, descriptions } = setup();
    releases.group(PATHS);
    releases.setShared(releases.groups.value[0].id, "description", { description: "EP" });

    releases.leave(["/a.wav"]);
    expect(releases.groups.value[0].trackPaths).toEqual(["/b.wav", "/c.wav"]);
    releases.leave(["/b.wav"]);

    expect(releases.groups.value).toEqual([]);
    expect(descriptions()).toEqual(["EP", "EP", "EP"]);
  });
});
