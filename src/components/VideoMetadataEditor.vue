<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useDiscogs } from "../composables/useDiscogs";
import { characters, isPast, localMinutes, metadataProblem, tagsLength } from "../lib/uploads";
import type { DiscogsRelease, DiscogsSearchResult, VideoMetadataItem } from "../types";
import type { YouTubePlaylist } from "../composables/useYouTube";
import Button from "./ui/Button.vue";
import Input from "./ui/Input.vue";
import Label from "./ui/Label.vue";
import Callout from "./ui/Callout.vue";
import SectionHeader from "./ui/SectionHeader.vue";
import SettingsRow from "./ui/SettingsRow.vue";
import DiscogsSearchResults from "./DiscogsSearchResults.vue";
import DiscogsListPicker from "./DiscogsListPicker.vue";
import SegmentedControl from "./ui/SegmentedControl.vue";
import InheritedNote from "./unified-upload/InheritedNote.vue";
import type { ReleaseField } from "../composables/useReleaseGroups";
import VideoPreview from "./VideoPreview.vue";
import {
  MAX_DESCRIPTION_LENGTH,
  MAX_TAGS_LENGTH,
  MAX_TITLE_LENGTH,
  YOUTUBE_CATEGORIES,
  YOUTUBE_PRIVACY_OPTIONS,
} from "../lib/constants";
import {
  Music,
  XCircle,
  Plus,
  Loader2,
  Lock,
  Unlock,
  Globe,
  EyeOff,
  ListVideo,
} from "lucide-vue-next";

const LINKS_HELP_URL = "https://support.google.com/youtube/answer/13748639";

const props = defineProps<{
  metadata: VideoMetadataItem;
  isProcessing?: boolean;
  videoPath?: string | null;
  showVideoPreview?: boolean;
  forcePrivateUploads?: boolean;
  playlists: YouTubePlaylist[];
  /** A release is edited: it has no title of its own. */
  editingRelease?: boolean;
  /** Set for a track of a release: the fields it changed. */
  changedFields?: ReleaseField[] | null;
  /** Links a release to the video shown when it was chosen, even if another one is shown by the time it loads. */
  linkRelease?: (release: DiscogsRelease) => void;
}>();

const emit = defineEmits<{
  (e: "update:metadata", field: keyof VideoMetadataItem, value: any): void;
  (e: "apply-template"): void;
  (e: "use-release", field: ReleaseField): void;
}>();

const updateMetadata = (field: keyof VideoMetadataItem, value: any) => emit("update:metadata", field, value);

const tagInput = ref("");
const addTag = () => {
  const tag = tagInput.value.trim();
  if (!tag) return;
  if (!props.metadata.tags.includes(tag)) updateMetadata("tags", [...props.metadata.tags, tag]);
  tagInput.value = "";
};
const removeTag = (tag: string) => updateMetadata("tags", props.metadata.tags.filter((t) => t !== tag));

const statusCallout = computed(() => {
  const problem = metadataProblem(props.metadata);
  if (!props.metadata.title.trim()) return { variant: "muted", message: "No title set. Add a title below." } as const;
  if (problem) return { variant: "warning", message: `This video ${problem}.` } as const;
  if (!props.metadata.description.trim()) {
    return { variant: "warning", message: "Description missing. Add a description for better discoverability." } as const;
  }
  return { variant: "success", message: "Title and description set. Ready to upload." } as const;
});

const {
  isAuthenticated: isDiscogsAuthenticated,
  error: discogsError,
  searchQuery,
  searchResults,
  isSearching,
  checkAuthStatus,
  authenticate: authenticateDiscogs,
  search,
  selectRelease,
} = useDiscogs();
onMounted(checkAuthStatus);

// Without a release, the title is the first thing to search for.
watch(
  [() => props.metadata.title, () => props.metadata.discogsRelease, isDiscogsAuthenticated],
  ([title, release, connected]) => {
    if (connected && !release && title.trim().length >= 3) searchQuery.value = title.trim();
  },
  { immediate: true },
);

let searchTimeout: ReturnType<typeof setTimeout> | undefined;
watch(searchQuery, (query) => {
  clearTimeout(searchTimeout);
  if (query.trim().length < 3) searchResults.value = [];
  else searchTimeout = setTimeout(() => search(query), 500);
});

const handleSelectDiscogsRelease = async (result: DiscogsSearchResult) => {
  const link = props.linkRelease;
  const release = await selectRelease(result);
  if (!release) return;
  searchQuery.value = "";
  link?.(release);
};
const clearDiscogsRelease = () => {
  updateMetadata("discogsRelease", null);
  updateMetadata("discogsReleaseId", null);
};

const schedule = computed(() => props.metadata.publishAt?.slice(0, 16) ?? "");

const PRIVACY_ICONS = { public: Globe, unlisted: EyeOff, private: Lock, draft: Lock } as const;
const privacyOptions = computed(() =>
  YOUTUBE_PRIVACY_OPTIONS.map((o) => ({
    ...o,
    icon: PRIVACY_ICONS[o.value],
    disabled:
      props.isProcessing ||
      (o.value !== "private" && props.forcePrivateUploads),
  }))
);
const hasLink = computed(() => /https?:\/\/|www\./i.test(props.metadata.description));
</script>

<template>
  <div class="space-y-6">
    <!-- Video Preview (optional) -->
    <div v-if="showVideoPreview && videoPath" class="space-y-2">
      <SectionHeader label="Video preview" />
      <VideoPreview :file-path="videoPath" label="" :compact="true" />
    </div>

    <!-- Status Callout -->
    <Callout v-if="!editingRelease" :variant="statusCallout.variant">
      {{ statusCallout.message }}
    </Callout>

    <!-- Title -->
    <div v-if="!editingRelease">
      <Label for="video-title">Title *</Label>
      <Input
        id="video-title"
        :model-value="metadata.title"
        @update:model-value="updateMetadata('title', $event)"
        placeholder="Enter video title (max 100 characters)"
        :maxlength="MAX_TITLE_LENGTH"
        class="mt-2"
        :disabled="isProcessing"
      />
      <p class="text-xs text-muted-foreground mt-1">
        {{ characters(metadata.title) }}/{{ MAX_TITLE_LENGTH }} characters
      </p>
    </div>

    <!-- Description -->
    <div>
      <Label for="video-description">Description</Label>
      <Callout variant="info" class="mt-2">
        Write your own below, or link a Discogs release underneath to auto-fill
        this and the tags from the catalog. Go to <strong>Settings</strong> to create custom description templates that combine your text with Discogs information in any order.
      </Callout>
      <textarea
        id="video-description"
        :value="metadata.description"
        @input="updateMetadata('description', ($event.target as HTMLTextAreaElement).value)"
        placeholder="Enter video description (max 5000 characters)"
        :maxlength="MAX_DESCRIPTION_LENGTH"
        rows="6"
        class="w-full mt-2 px-3 py-2 rounded-md border border-input bg-background text-sm ring-offset-background placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:opacity-50"
        :disabled="isProcessing"
      />
      <p class="text-xs text-muted-foreground mt-1">
        {{ characters(metadata.description) }}/{{ MAX_DESCRIPTION_LENGTH }} characters
      </p>
      <p v-if="hasLink" data-testid="link-hint" class="text-xs text-amber-700 dark:text-amber-300 mt-1">
        YouTube makes links clickable only for channels with access to advanced features.
        <button type="button" class="underline cursor-pointer" @click="openUrl(LINKS_HELP_URL)">How to get it</button>
      </p>
      <div class="mt-2 flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          @click="emit('apply-template')"
          :disabled="isProcessing"
        >
          <ListVideo class="h-4 w-4 mr-2" />
          Apply template
        </Button>
      </div>
      <InheritedNote
        v-if="changedFields"
        field="description"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />
      <!-- Slot for additional content after description (e.g., "Apply to all" button) -->
      <slot name="after-description"></slot>
    </div>

    <!-- Discogs Integration -->
    <div v-if="isDiscogsAuthenticated" class="space-y-4 p-4 rounded-lg border bg-muted/50">
      <div class="space-y-1">
        <Label class="text-base font-semibold">Or fill from Discogs</Label>
        <p class="text-xs text-muted-foreground">
          Search and link a release to fill an empty description and empty tags
          from the catalog. What you wrote yourself is kept.
        </p>
      </div>

      <div v-if="metadata.discogsRelease" class="p-3 rounded-md bg-background border">
        <div class="flex items-start gap-3">
          <div
            class="w-16 h-16 rounded bg-muted shrink-0 flex items-center justify-center"
          >
            <Music class="h-6 w-6 text-muted-foreground" />
          </div>
          <div class="flex-1 min-w-0">
            <p class="font-medium truncate">
              {{ metadata.discogsRelease.title }}
            </p>
            <p
              v-if="metadata.discogsRelease.artists.length > 0"
              class="text-sm text-muted-foreground"
            >
              {{ metadata.discogsRelease.artists.map((a) => a.name).join(", ") }}
            </p>
            <p
              v-if="metadata.discogsRelease.year"
              class="text-xs text-muted-foreground"
            >
              {{ metadata.discogsRelease.year }}
            </p>
            <p
              v-if="metadata.discogsRelease.labels.length > 0"
              class="text-xs text-muted-foreground"
            >
              {{ metadata.discogsRelease.labels.map((l) => l.name).join(", ") }}
            </p>
          </div>
          <button
            type="button"
            aria-label="Unlink the release"
            @click="clearDiscogsRelease"
            class="cursor-pointer text-muted-foreground hover:text-destructive"
            :disabled="isProcessing"
          >
            <XCircle class="h-4 w-4" />
          </button>
        </div>
      </div>

      <div v-else class="space-y-2">
        <div class="relative">
          <Input
            v-model="searchQuery"
            placeholder="Search by artist, title... (autocomplete)"
            class="flex-1"
            @keyup.enter="search(searchQuery)"
            :disabled="isProcessing"
          />
          <Loader2
            v-if="isSearching"
            class="absolute right-3 top-1/2 -translate-y-1/2 h-4 w-4 animate-spin text-muted-foreground"
          />
        </div>
        <DiscogsSearchResults
          :results="searchResults"
          :is-disabled="isProcessing"
          :is-loading="isSearching"
          @select="handleSelectDiscogsRelease"
        />
        <DiscogsListPicker :is-disabled="isProcessing" @select="handleSelectDiscogsRelease" />
      </div>
    </div>

    <div v-else class="p-4 rounded-lg border bg-muted/30">
      <SettingsRow
        :icon="Lock"
        title="Fill description and metadata from Discogs"
        description="Connect Discogs to search and link a release, then fill the description and tags from the catalog."
      >
        <Button
          @click="authenticateDiscogs"
          variant="outline"
          size="sm"
          class="shrink-0"
        >
          <Unlock class="h-4 w-4 mr-2" />
          Connect
        </Button>
      </SettingsRow>
    </div>

    <p v-if="discogsError" role="alert" class="text-sm text-destructive">{{ discogsError }}</p>

    <InheritedNote
        v-if="changedFields && (isDiscogsAuthenticated || metadata.discogsRelease)"
        field="release"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />

    <!-- Tags -->
    <div>
      <Label>Tags</Label>
      <div class="flex gap-2 mt-2">
        <Input
          v-model="tagInput"
          placeholder="Add tag (press Enter)"
          class="flex-1"
          @keyup.enter="addTag"
          :disabled="isProcessing"
        />
        <Button
          @click="addTag"
          :disabled="isProcessing || !tagInput.trim()"
        >
          <Plus class="h-4 w-4" />
        </Button>
      </div>
      <div v-if="metadata.tags.length > 0" class="flex flex-wrap gap-2 mt-2">
        <span
          v-for="tag in metadata.tags"
          :key="tag"
          class="inline-flex items-center gap-1 px-2 py-1 rounded-md bg-secondary text-secondary-foreground text-sm"
        >
          {{ tag }}
          <button
            type="button"
            :aria-label="`Remove tag ${tag}`"
            @click="removeTag(tag)"
            class="cursor-pointer hover:text-destructive"
            :disabled="isProcessing"
          >
            <XCircle class="h-3 w-3" />
          </button>
        </span>
      </div>
      <p class="text-xs text-muted-foreground mt-1">
        {{ tagsLength(metadata.tags) }}/{{ MAX_TAGS_LENGTH }} characters
      </p>
      <InheritedNote
        v-if="changedFields"
        field="tags"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />
      <slot name="after-tags" />
    </div>

    <!-- Category -->
    <div>
      <Label for="video-category">Category</Label>
      <select
        id="video-category"
        :value="metadata.categoryId"
        @change="updateMetadata('categoryId', ($event.target as HTMLSelectElement).value)"
        class="w-full mt-2 px-3 py-2 rounded-md border border-input bg-background text-sm ring-offset-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:opacity-50"
        :disabled="isProcessing"
      >
        <option
          v-for="cat in YOUTUBE_CATEGORIES"
          :key="cat.value"
          :value="cat.value"
        >
          {{ cat.label }}
        </option>
      </select>
      <InheritedNote
        v-if="changedFields"
        field="category"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />
      <slot name="after-category" />
    </div>

    <!-- Privacy Status -->
    <div>
      <Callout
        v-if="forcePrivateUploads"
        variant="warning"
        title="Limited to private uploads"
        class="mb-4"
      >
        <p class="mb-2">
          Uploads are limited to <strong>private</strong> until our app is
          verified by YouTube.
        </p>
        <p>
          We are working on verification. Public, unlisted, and draft are
          disabled for now.
        </p>
      </Callout>
      <Label>Privacy &amp; scheduling</Label>
      <div class="mt-2">
        <SegmentedControl
          :model-value="metadata.privacyStatus"
          @update:model-value="updateMetadata('privacyStatus', $event)"
          :options="privacyOptions"
          aria-label="Privacy status"
        >
          <template #option="{ option }">
            <component v-if="option.icon" :is="option.icon" class="h-4 w-4" />
            <span>{{ option.label }}</span>
          </template>
        </SegmentedControl>
      </div>
      <p class="text-xs text-muted-foreground mt-2">
        Select <strong>Private</strong> to enable scheduling options. Private videos can be scheduled to go public at a specific date and time.
      </p>
      <div v-if="metadata.privacyStatus === 'private'" class="mt-3">
        <Label class="text-muted-foreground font-normal"
          >Schedule for (optional)</Label
        >
        <div class="relative">
          <input
            type="datetime-local"
            :value="schedule"
            :min="localMinutes(new Date())"
            @input="updateMetadata('publishAt', ($event.target as HTMLInputElement).value || null)"
            :disabled="isProcessing"
            class="w-full mt-2 px-3 py-2 rounded-md border border-input bg-background text-sm ring-offset-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:opacity-50 cursor-pointer"
            :class="metadata.publishAt ? 'pr-10' : 'text-transparent'"
          />
          <div
            v-if="!metadata.publishAt"
            class="absolute left-3 top-1/2 -translate-y-1/2 mt-1 pointer-events-none text-sm text-muted-foreground"
          >
            Click to schedule publication time
          </div>
          <button
            v-if="metadata.publishAt"
            @click="updateMetadata('publishAt', null)"
            :disabled="isProcessing"
            class="absolute right-2 top-1/2 -translate-y-1/2 mt-1 p-1 rounded-sm text-muted-foreground hover:text-destructive hover:bg-destructive/10 transition-colors cursor-pointer"
            aria-label="Clear schedule"
            type="button"
          >
            <XCircle class="h-4 w-4" />
          </button>
        </div>
        <p class="text-xs text-muted-foreground mt-1">
          Video will go public at this time. Leave empty to keep private.
        </p>
        <p v-if="isPast(metadata.publishAt)" role="alert" class="text-xs text-destructive mt-1">
          This date is in the past. Choose a later one, or clear it.
        </p>
      </div>
      <InheritedNote
        v-if="changedFields"
        field="privacy"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />
      <slot name="after-privacy" />
    </div>

    <!-- Playlist -->
    <div>
      <Label class="flex items-center gap-2">
        <ListVideo class="h-4 w-4" />
        Add to playlist (optional)
      </Label>
      <select
        :value="metadata.playlistId ?? ''"
        @change="updateMetadata('playlistId', ($event.target as HTMLSelectElement).value || null)"
        :disabled="isProcessing"
        class="w-full mt-2 px-3 py-2 rounded-md border border-input bg-background text-sm ring-offset-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:opacity-50"
      >
        <option value="">None</option>
        <option
          v-for="p in playlists"
          :key="p.id"
          :value="p.id"
        >
          {{ p.title }}
        </option>
      </select>
      <InheritedNote
        v-if="changedFields"
        field="playlist"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />
    </div>

    <!-- Made for Kids -->
    <div class="flex items-center gap-2 p-4 rounded-lg border bg-muted/50">
      <input
        type="checkbox"
        id="madeForKids"
        :checked="metadata.selfDeclaredMadeForKids"
        @change="updateMetadata('selfDeclaredMadeForKids', ($event.target as HTMLInputElement).checked)"
        class="w-4 h-4 cursor-pointer"
        :disabled="isProcessing"
      />
      <label for="madeForKids" class="cursor-pointer flex-1">
        <span class="font-medium">Made for Kids</span>
        <p class="text-xs text-muted-foreground mt-1">
          Indicates whether the video is intended for children
        </p>
      </label>
    </div>
    <InheritedNote
        v-if="changedFields"
        field="madeForKids"
        :changed="changedFields"
        :disabled="isProcessing"
        @use-release="emit('use-release', $event)"
      />
  </div>
</template>
