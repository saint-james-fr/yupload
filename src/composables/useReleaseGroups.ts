/**
 * Tracks of one release share their image and metadata.
 * The per-track maps stay what the pipeline reads: writing a shared value copies it to every
 * track of the group that has not changed that field.
 */
import { ref, type Ref } from "vue";
import type { AudioImagePair, AudioMetadata, DiscogsRelease } from "../types";

type ReleaseMetadata = {
  discogsRelease: DiscogsRelease | null;
  discogsReleaseId: number | null;
  description: string;
  tags: string[];
  categoryId: string;
  privacyStatus: string;
  publishAt: string | null;
  playlistId: string | null;
  selfDeclaredMadeForKids: boolean;
};

/** Metadata keys behind each shared field. Titles stay per track. */
export const METADATA_FIELDS = {
  release: ["discogsRelease", "discogsReleaseId"],
  description: ["description"],
  tags: ["tags"],
  category: ["categoryId"],
  privacy: ["privacyStatus", "publishAt"],
  playlist: ["playlistId"],
  madeForKids: ["selfDeclaredMadeForKids"],
} as const satisfies Record<string, ReadonlyArray<keyof ReleaseMetadata>>;

export type ReleaseField = "image" | keyof typeof METADATA_FIELDS;
export const RELEASE_FIELDS: ReleaseField[] = ["image", ...(Object.keys(METADATA_FIELDS) as Array<keyof typeof METADATA_FIELDS>)];

export const releaseFieldOf = (key: string): ReleaseField | null =>
  (Object.keys(METADATA_FIELDS) as Array<keyof typeof METADATA_FIELDS>).find((field) =>
    (METADATA_FIELDS[field] as readonly string[]).includes(key),
  ) ?? null;

type Value = Record<string, any>;

export type ReleaseGroup = {
  id: number;
  name: string;
  trackPaths: string[];
  shared: Record<ReleaseField, Value>;
  /** Fields each track changed by hand. */
  changed: Record<string, ReleaseField[]>;
};

type Track = { path: string; metadata: AudioMetadata | null };

/** A value no one has set yet: the track takes the release value instead of keeping its own. */
const isUnset = (field: ReleaseField, value: Value): boolean => {
  switch (field) {
    case "image":
      return !value.imagePath && !value.imageUrl && !value.usePrevious && value.imageStyle !== "background-only";
    case "release":
      return !value.discogsRelease;
    case "description":
      return !value.description;
    case "tags":
      return !value.tags?.length;
    case "playlist":
      return !value.playlistId;
    default:
      return false;
  }
};

const same = (a: Value, b: Value) => JSON.stringify(a) === JSON.stringify(b);

export function useReleaseGroups<M extends ReleaseMetadata>(
  pairs: Ref<Map<string, AudioImagePair>>,
  metadata: Ref<Map<string, M>>,
) {
  const groups = ref<ReleaseGroup[]>([]);
  let nextId = 1;

  const read = (field: ReleaseField, path: string): Value => {
    if (field === "image") {
      const { audioPath: _, ...image } = pairs.value.get(path) ?? ({} as AudioImagePair);
      return image;
    }
    const track = metadata.value.get(path) as Value | undefined;
    return Object.fromEntries(METADATA_FIELDS[field].map((key) => [key, track?.[key]]));
  };

  const write = (field: ReleaseField, path: string, value: Value) => {
    if (field === "image") {
      pairs.value.set(path, { ...(value as Omit<AudioImagePair, "audioPath">), audioPath: path });
      return;
    }
    const track = metadata.value.get(path);
    if (track) metadata.value.set(path, { ...track, ...value });
  };

  const groupOf = (path: string) => groups.value.find((g) => g.trackPaths.includes(path));
  const isChanged = (path: string, field: ReleaseField) => !!groupOf(path)?.changed[path]?.includes(field);

  const setShared = (id: number, field: ReleaseField, value: Value) => {
    const group = groups.value.find((g) => g.id === id);
    if (!group) return;
    group.shared[field] = value;
    group.trackPaths.filter((path) => !isChanged(path, field)).forEach((path) => write(field, path, value));
  };

  const markChanged = (path: string, field: ReleaseField) => {
    const group = groupOf(path);
    if (group && !isChanged(path, field)) group.changed[path] = [...(group.changed[path] ?? []), field];
  };

  const useShared = (path: string, field: ReleaseField) => {
    const group = groupOf(path);
    if (!group) return;
    group.changed[path] = (group.changed[path] ?? []).filter((f) => f !== field);
    write(field, path, group.shared[field]);
  };

  /** Takes tracks out of their group; they keep their values. A group of one is dissolved. */
  const leave = (paths: string[]) => {
    for (const group of groups.value) {
      group.trackPaths = group.trackPaths.filter((path) => !paths.includes(path));
      paths.forEach((path) => delete group.changed[path]);
    }
    groups.value = groups.value.filter((g) => g.trackPaths.length > 1);
  };

  const ungroup = (id: number) => {
    groups.value = groups.value.filter((g) => g.id !== id);
  };

  /** A track with its own value keeps it, marked as changed; the others take the release value. */
  const group = (paths: string[], name?: string) => {
    if (paths.length < 2) return;
    leave(paths);
    const base = name || `Release ${nextId}`;
    let unique = base;
    for (let n = 2; groups.value.some((g) => g.name === unique); n++) unique = `${base} (${n})`;
    const created: ReleaseGroup = {
      id: nextId++,
      name: unique,
      trackPaths: [...paths],
      shared: {} as ReleaseGroup["shared"],
      changed: {},
    };
    groups.value.push(created);
    for (const field of RELEASE_FIELDS) {
      const source = paths.find((path) => !isUnset(field, read(field, path))) ?? paths[0];
      const value = read(field, source);
      created.shared[field] = value;
      for (const path of paths) {
        const own = read(field, path);
        if (isUnset(field, own)) write(field, path, value);
        else if (!same(own, value)) markChanged(path, field);
      }
    }
  };

  /**
   * Changes tracks from outside the screen. A release entirely targeted takes the value itself;
   * a track of a release targeted alone counts as changed by hand.
   */
  const assign = (paths: string[], field: ReleaseField, patch: Value) => {
    const whole = groups.value.filter((g) => g.trackPaths.every((path) => paths.includes(path)));
    for (const release of whole) {
      release.shared[field] = { ...release.shared[field], ...patch };
      for (const path of release.trackPaths) {
        release.changed[path] = (release.changed[path] ?? []).filter((f) => f !== field);
        write(field, path, release.shared[field]);
      }
    }
    for (const path of paths.filter((p) => !whole.some((g) => g.trackPaths.includes(p)))) {
      write(field, path, { ...read(field, path), ...patch });
      markChanged(path, field);
    }
  };

  const groupByAlbum = (tracks: Track[]) => {
    const albums = new Map<string, string[]>();
    for (const track of tracks) {
      const album = track.metadata?.album?.trim();
      if (album && !groupOf(track.path)) albums.set(album, [...(albums.get(album) ?? []), track.path]);
    }
    albums.forEach((paths, album) => group(paths, album));
  };

  const clear = () => {
    groups.value = [];
  };

  return { groups, assign, group, groupByAlbum, leave, ungroup, clear, groupOf, isChanged, markChanged, setShared, useShared };
}
