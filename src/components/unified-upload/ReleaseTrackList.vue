<script setup lang="ts">
import { computed, ref } from "vue";
import type { ReleaseField, ReleaseGroup } from "../../composables/useReleaseGroups";
import Button from "../ui/Button.vue";
import SelectableListItem, { type SelectableListItemStatus } from "../SelectableListItem.vue";
import { Disc3 } from "lucide-vue-next";

/** The track list of a batch, with a header row above the tracks of each release. */
const props = defineProps<{
  tracks: Array<{ path: string; name: string }>;
  groups: ReleaseGroup[];
  selectedIndex: number | null;
  selectedGroupId: number | null;
  status: (path: string) => SelectableListItemStatus;
  disabled?: boolean;
}>();

const emit = defineEmits<{
  (e: "select", index: number): void;
  (e: "select-group", id: number): void;
  (e: "remove", index: number): void;
  (e: "group", paths: string[]): void;
  (e: "leave", paths: string[]): void;
  (e: "ungroup", id: number): void;
}>();

const checked = ref(new Set<string>());
const checkedPaths = computed(() => props.tracks.map((t) => t.path).filter((p) => checked.value.has(p)));
const canLeave = computed(() => checkedPaths.value.some((p) => props.groups.some((g) => g.trackPaths.includes(p))));

type Row =
  | { group: ReleaseGroup; track?: undefined }
  | { group?: undefined; track: { path: string; name: string }; index: number; origin: string | null };

const FIELD_NAMES: Record<ReleaseField, string> = {
  image: "image",
  release: "release",
  description: "description",
  tags: "tags",
  category: "category",
  privacy: "privacy",
  playlist: "playlist",
  madeForKids: "audience",
};

const originOf = (group: ReleaseGroup, path: string) => {
  const changed = group.changed[path] ?? [];
  return changed.length ? `${changed.map((f) => FIELD_NAMES[f]).join(", ")} changed` : "from release";
};

/** A release sits where its first track is; its other tracks follow it. */
const rows = computed<Row[]>(() => {
  const entries = props.tracks.map((track, index) => ({ track, index }));
  const shown = new Set<number>();
  return entries.flatMap(({ track, index }): Row[] => {
    const group = props.groups.find((g) => g.trackPaths.includes(track.path));
    if (!group) return [{ track, index, origin: null }];
    if (shown.has(group.id)) return [];
    shown.add(group.id);
    const members = entries.filter((e) => group.trackPaths.includes(e.track.path));
    return [{ group }, ...members.map((e) => ({ ...e, origin: originOf(group, e.track.path) }))];
  });
});

const toggle = (path: string) => {
  if (!checked.value.delete(path)) checked.value.add(path);
};

const act = (event: "group" | "leave") => {
  if (event === "group") emit("group", checkedPaths.value);
  else emit("leave", checkedPaths.value);
  checked.value.clear();
};
</script>

<template>
  <div class="flex flex-col flex-1 min-h-0">
    <div v-if="checkedPaths.length" class="flex flex-wrap gap-2 mb-2">
      <Button v-if="checkedPaths.length > 1" size="sm" variant="outline" :disabled="disabled" @click="act('group')">
        Group selected
      </Button>
      <Button v-if="canLeave" size="sm" variant="ghost" :disabled="disabled" @click="act('leave')">
        Remove from release
      </Button>
    </div>
    <div class="space-y-1 max-h-[600px] overflow-y-auto flex-1 min-h-0">
      <template v-for="row in rows" :key="row.group ? `release-${row.group.id}` : row.track.path">
        <div v-if="row.group" data-testid="release-header" class="flex items-center gap-2 pt-2 pl-1">
          <button
            type="button"
            class="flex flex-1 items-center gap-2 min-w-0 rounded-md border-2 py-1 px-2 text-left cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
            :class="selectedGroupId === row.group.id ? 'border-primary bg-primary/5' : 'border-transparent hover:border-primary/30'"
            :aria-pressed="selectedGroupId === row.group.id"
            :disabled="disabled"
            @click="emit('select-group', row.group.id)"
          >
            <Disc3 class="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden />
            <span class="text-sm font-semibold truncate">{{ row.group.name }}</span>
            <span class="text-xs text-muted-foreground shrink-0">{{ row.group.trackPaths.length }} tracks</span>
          </button>
          <Button size="sm" variant="ghost" class="shrink-0" :disabled="disabled" @click="emit('ungroup', row.group.id)">
            Ungroup
          </Button>
        </div>
        <div v-else class="flex items-center gap-2" :class="row.origin ? 'pl-5' : ''">
          <input
            v-if="tracks.length > 1"
            type="checkbox"
            class="w-4 h-4 shrink-0 cursor-pointer"
            :aria-label="`Select ${row.track.name}`"
            :checked="checked.has(row.track.path)"
            :disabled="disabled"
            @change="toggle(row.track.path)"
          />
          <SelectableListItem
            class="min-w-0"
            :is-selected="selectedGroupId === null && selectedIndex === row.index"
            :status="status(row.track.path)"
            :disabled="disabled"
            @select="emit('select', row.index)"
            @remove="emit('remove', row.index)"
          >
            <template #content>
              <slot :track="row.track" />
              <span v-if="row.origin" data-testid="track-origin" class="text-xs text-muted-foreground truncate block">
                {{ row.origin }}
              </span>
            </template>
          </SelectableListItem>
        </div>
      </template>
    </div>
  </div>
</template>
