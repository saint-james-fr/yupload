import { describe, expect, it } from "vitest";
import { defaultPair } from "./creation-helpers";

describe("defaultPair", () => {
  it("applies the saved creation defaults", () => {
    const pair = defaultPair("/music/a.wav", {
      default_image_style: "fit16x9",
      default_fit_mode: "cover",
      default_background_predefined_id: "bg1",
    });
    expect(pair).toMatchObject({
      audioPath: "/music/a.wav",
      imagePath: null,
      imageStyle: "fit16x9",
      fitMode: "cover",
      backgroundPredefinedId: "bg1",
    });
  });
});
