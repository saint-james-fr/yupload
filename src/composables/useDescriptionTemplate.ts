import { usePreferences } from "./usePreferences";
import type { DescriptionTemplate, DescriptionTagKey, DiscogsRelease, VideoMetadataItem } from "../types";

type Described = Pick<VideoMetadataItem, "title" | "description" | "tags">;

/** Every description and tag list the app wrote: the user's own text is never replaced by a release. */
const written = new Set<string>();
const remember = <T extends string | string[]>(value: T): T => {
  written.add(JSON.stringify(value));
  return value;
};
const isOurs = (value: string | string[]) => value.length === 0 || written.has(JSON.stringify(value));

/** What a release says when the user's template gives nothing. */
const BASIC_TEMPLATE = (["artist", "release", "year", "label", "genres", "styles", "discogsUrl"] as const).map(
  (tagKey) => ({ id: tagKey, type: "tag", enabled: true, tagKey }),
) as DescriptionTemplate;

export function useDescriptionTemplate() {
  const { preferences } = usePreferences();

  const cleanDiscogsName = (name: string): string => {
    return name.replace(/\s*\(\d+\)\s*$/, "");
  };

  const valueForTagKey = (
    tagKey: DescriptionTagKey | undefined,
    release: DiscogsRelease | null,
    video: Pick<Described, "title">
  ): string | null => {
    if (!tagKey) return null;
    if (!release) {
      if (tagKey === "release") return video.title || null;
      return null;
    }

    switch (tagKey) {
      case "artist": {
        if (release.artists.length === 0) return null;
        const cleaned = release.artists.map(a => cleanDiscogsName(a.name));
        return `Artists: ${cleaned.join(", ")}`;
      }
      case "release":
        return `Release: ${release.title}`;
      case "year":
        return release.year ? `Year: ${release.year}` : null;
      case "label": {
        if (release.labels.length === 0) return null;
        const cleaned = [...new Set(release.labels.map(l => cleanDiscogsName(l.name)))];
        return `Label: ${cleaned.join(", ")}`;
      }
      case "catalogNumber": {
        if (release.labels.length === 0) return null;
        const catnos = [...new Set(release.labels.map(l => l.catno).filter((c): c is string => c !== null))];
        return catnos.length > 0 ? `Catalogue Number: ${catnos.join(", ")}` : null;
      }
      case "genres":
        return release.genres.length > 0 ? `Genres: ${release.genres.join(", ")}` : null;
      case "styles":
        return release.styles.length > 0 ? `Styles: ${release.styles.join(", ")}` : null;
      case "discogsUrl": {
        const url = release.uri || `https://www.discogs.com/release/${release.id}`;
        return `Discogs: ${url}`;
      }
      default:
        return null;
    }
  };

  const buildDescriptionFromTemplate = (
    template: DescriptionTemplate | null | undefined,
    release: DiscogsRelease | null,
    video: Pick<Described, "title">
  ): string | null => {
    if (!template || template.length === 0) return null;
    const activeBlocks = template.filter(b => b.enabled);
    if (activeBlocks.length === 0) return null;

    const lines: string[] = [];
    for (const block of activeBlocks) {
      if (block.type === "tag") {
        const value = valueForTagKey(block.tagKey, release, video);
        if (value) lines.push(value);
      } else if (block.type === "text" && block.content) {
        lines.push(block.content);
      }
    }
    return lines.length > 0 ? lines.join("\n") : null;
  };

  const template = () => preferences.value.preferences?.description_template_blocks;

  /** All a release gives a video. A release without genres, artists or labels leaves the tags alone. */
  const fieldsFromRelease = (release: DiscogsRelease, video: Pick<Described, "title">) => {
    const tags = [
      ...new Set([
        ...release.genres,
        ...release.styles,
        ...release.artists.map((a) => cleanDiscogsName(a.name)),
        ...release.labels.map((l) => cleanDiscogsName(l.name)),
      ]),
    ];
    return {
      discogsRelease: release,
      discogsReleaseId: release.id,
      description: remember(
        buildDescriptionFromTemplate(template(), release, video) ??
          buildDescriptionFromTemplate(BASIC_TEMPLATE, release, video)!,
      ),
      ...(tags.length ? { tags: remember(tags) } : {}),
    };
  };

  /** Links a release to a video: what the user wrote stays, what the app filled in follows the release. */
  const linkRelease = (release: DiscogsRelease, video: Described): Partial<VideoMetadataItem> => {
    const { description, tags, ...link } = fieldsFromRelease(release, video);
    return {
      ...link,
      ...(isOurs(video.description) ? { description } : {}),
      ...(tags && isOurs(video.tags) ? { tags } : {}),
    };
  };

  /** What the user's template says about a video, or null when it says nothing. */
  const templateDescription = (video: Pick<VideoMetadataItem, "title" | "discogsRelease">) => {
    const description = buildDescriptionFromTemplate(template(), video.discogsRelease, video);
    return description && remember(description);
  };

  return { fieldsFromRelease, linkRelease, templateDescription };
}
