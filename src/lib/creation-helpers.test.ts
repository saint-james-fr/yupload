import { describe, expect, it } from "vitest";
import { hasImage, newPair, toImageInput } from "./creation-helpers";

const COVER = "data:image/png;base64,AA";

describe("the image of a new track", () => {
  it("applies the saved creation defaults", () => {
    const pair = newPair(
      { path: "/music/a.wav" },
      { default_image_style: "fit16x9", default_fit_mode: "cover", default_background_predefined_id: "bg1" },
    );
    expect(pair).toMatchObject({
      audioPath: "/music/a.wav",
      imagePath: null,
      imageStyle: "fit16x9",
      fitMode: "cover",
      backgroundPredefinedId: "bg1",
    });
  });

  it("takes the cover of a tagged file only", () => {
    expect(newPair({ path: "/a", metadata: { artist: "Ann", image_data_url: COVER } as any }).imageUrl).toBe(COVER);
    expect(newPair({ path: "/a", metadata: { image_data_url: COVER } as any }).imageUrl).toBeNull();
  });
});

describe("the image sent to the back end", () => {
  const pair = (patch: object) => ({ ...newPair({ path: "/a" }), ...patch });

  it("needs a background for a background-only video, and ignores the main image", () => {
    const only = pair({ imageStyle: "background-only", imagePath: "/cover.jpg" });
    expect(hasImage(only)).toBe(false);
    expect(() => toImageInput(only, "Demo")).toThrow("“Demo” has no image");
    expect(toImageInput({ ...only, backgroundPredefinedId: "bg1" }, "Demo")).toEqual({
      image_style: "background-only",
      background_predefined_id: "bg1",
    });
  });

  it("falls back to the automatic style when a custom background is missing", () => {
    expect(toImageInput(pair({ imageStyle: "custom-background", imagePath: "/c.jpg" }), "").image_style).toBe("automatic");
  });
});
