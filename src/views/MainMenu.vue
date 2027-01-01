<script setup lang="ts">
import { computed, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Upload, Settings, Music, History, Sparkles, Loader2, HelpCircle, Shield, CircleCheck, Clock } from "lucide-vue-next";
import { useYouTube } from "../composables/useYouTube";
import { useDiscogs } from "../composables/useDiscogs";
import { hasRunningUpload, sessions, type UploadSession } from "../composables/useUploadJobs";
import Callout from "../components/ui/Callout.vue";
import { DiscAlbum } from "lucide-vue-next";
import AccountRow from "../components/AccountRow.vue";
import Button from "../components/ui/Button.vue";

const emit = defineEmits<{
  (e: "select", view: "upload" | "unified-upload" | "settings" | "normalize" | "history" | "faq" | "privacy"): void;
  (e: "open", session: UploadSession): void;
}>();

// Audio Tools shares the progress events of a run. An upload screen opened meanwhile
// prepares the next batch.
const isBlocked = (view: string) => view === "normalize" && hasRunningUpload();

const listed = computed(() =>
  sessions.filter((s) => !s.seen && (s.state !== "draft" || (s.next && s.filled))),
);
const statusOf = (session: UploadSession) =>
  ({
    running: session.label,
    done: "Upload finished",
    queued: "Next batch: waiting to start",
    draft: session.approval
      ? "An agent asks to publish: check it"
      : session.agent
        ? "Batch from an agent: not started"
        : "Next batch: not started",
  })[session.state];

const selectView = (view: "upload" | "unified-upload" | "settings" | "normalize" | "history" | "faq" | "privacy") => {
  if (isBlocked(view)) return;
  // Prevent access to upload actions if YouTube is not connected
  if ((view === "unified-upload" || view === "upload") && !youtube.isAuthenticated.value) {
    // Show modal or alert - for now just return
    return;
  }
  emit("select", view);
};

// Connection status
const youtube = useYouTube();
const discogs = useDiscogs();

// Load data on mount
onMounted(async () => {
  await Promise.all([
    youtube.checkAuthStatus(),
    discogs.checkAuthStatus()
  ]);
});

// Asked on click only, to spare API quota. YouTube's home page if the channel can't be read.
const openChannel = async () => {
  let url: string | null = null;
  try {
    url = await invoke<string | null>("get_youtube_channel_url");
  } catch (err) {
    console.error("Failed to read the YouTube channel:", err);
  }
  await openUrl(url ?? "https://www.youtube.com/");
};

const openDiscogs = () => openUrl("https://www.discogs.com/");

// Handle connect clicks
const connectYouTube = async (e?: Event) => {
  if (e) {
    e.stopPropagation();
  }
  if (!youtube.isAuthenticated.value) {
    await youtube.authenticate();
    await youtube.checkAuthStatus();
  }
};

const connectDiscogs = async (e: Event) => {
  e.stopPropagation();
  if (!discogs.isAuthenticated.value) {
    await discogs.authenticate();
    await discogs.checkAuthStatus();
  }
};

</script>

<template>
  <div class="main-menu-container">
    <!-- Header -->
    <header class="main-menu-header">
      <h1 class="main-menu-title">Yupload</h1>
      <p class="main-menu-subtitle">All-in-one tool for music ripping and video uploads</p>
    </header>

    <!-- YouTube Connection Warning (shown at top when not connected) -->
    <div v-if="!youtube.isAuthenticated.value" class="connection-warning">
      <Callout variant="warning">
        <div class="flex items-start justify-between gap-3">
          <div class="flex-1">
            <p class="font-medium mb-1">YouTube connection required</p>
            <p class="text-sm opacity-90">Connect your YouTube account to create and upload videos.</p>
          </div>
          <Button
            @click="connectYouTube"
            variant="outline"
            size="sm"
            class="shrink-0 hover:bg-amber-500/10 hover:border-amber-500/70 text-amber-200 border-amber-500/50"
          >
            <Loader2 v-if="youtube.isAuthenticating.value" class="h-3.5 w-3.5 mr-1.5 animate-spin" />
            <svg v-else class="h-3.5 w-3.5 mr-1.5 shrink-0" viewBox="0 0 24 24">
              <path fill="currentColor" d="M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z"/>
            </svg>
            {{ youtube.isAuthenticating.value ? "Reopen sign-in page" : "Connect YouTube" }}
          </Button>
        </div>
      </Callout>
    </div>

    <div v-if="listed.length > 0" class="upload-jobs" role="status">
      <button
        v-for="session in listed"
        :key="session.id"
        type="button"
        class="upload-job"
        @click="emit('open', session)"
      >
        <Loader2 v-if="session.state === 'running'" class="h-4 w-4 animate-spin" />
        <CircleCheck v-else-if="session.state === 'done'" class="h-4 w-4" />
        <Clock v-else class="h-4 w-4" />
        <span>{{ statusOf(session) }}</span>
        <span class="upload-job-open">Show</span>
      </button>
      <p v-if="hasRunningUpload()" class="upload-jobs-note">
        You can prepare the next batch. Audio Tools is available when the upload is finished.
      </p>
    </div>

    <!-- Main Actions -->
    <nav class="main-menu-nav" aria-label="Main navigation">
      <!-- Hero Action: Create Videos & Upload to YouTube -->
      <div class="hero-section">
        <button 
          class="menu-item menu-item-hero"
          :class="{ 'menu-item-disabled': !youtube.isAuthenticated.value }"
          style="--delay: 0"
          @click="selectView('unified-upload')"
          aria-label="Create Videos & Upload to YouTube: Just bring your audio files. We'll create professional YouTube-ready videos with images, add metadata, and upload everything automatically."
        >
          <div class="menu-item-icon menu-item-icon-hero">
            <Sparkles class="icon icon-hero" />
          </div>
          <div class="menu-item-content">
            <h2 class="menu-item-title menu-item-title-hero">Create Videos & Upload to YouTube</h2>
            <p class="menu-item-description menu-item-description-hero">
              Just bring your audio files. We'll create professional YouTube-ready videos with images, add metadata, and upload everything automatically.
            </p>
          </div>
        </button>
      </div>

      <!-- Secondary Actions -->
      <div class="secondary-section">
        <div class="menu-grid-secondary">
          <!-- Upload Existing Videos -->
          <button 
            class="menu-item menu-item-secondary"
            :class="{ 'menu-item-disabled': !youtube.isAuthenticated.value }"
            style="--delay: 1"
            @click="selectView('upload')"
            aria-label="Upload Existing Videos: upload existing videos to YouTube with Discogs metadata"
          >
            <div class="menu-item-icon">
              <Upload class="icon" />
            </div>
            <div class="menu-item-content">
              <h2 class="menu-item-title">Upload Existing Videos</h2>
              <p class="menu-item-description">
                Already have videos ready? Upload them to YouTube with automatic metadata from Discogs—titles, descriptions, and tags included.
              </p>
            </div>
          </button>

          <!-- Audio Tools -->
          <button 
            class="menu-item menu-item-secondary"
            :class="{ 'menu-item-disabled': isBlocked('normalize') }"
            style="--delay: 1.5"
            @click="selectView('normalize')"
            aria-label="Audio Tools: Perfect your audio files. Normalize volume levels, remove low-frequency rumble, and ensure consistent quality across all tracks."
          >
            <div class="menu-item-icon">
              <Music class="icon" />
            </div>
            <div class="menu-item-content">
              <h2 class="menu-item-title">Audio Tools</h2>
              <p class="menu-item-description">
                Perfect your audio files. Normalize volume levels, remove low-frequency rumble, and ensure consistent quality across all tracks.
              </p>
            </div>
          </button>
        </div>
      </div>

      <!-- Accounts -->
      <div class="menu-grid-secondary">
        <AccountRow
          name="YouTube"
          :connected="youtube.isAuthenticated.value"
          :connecting="youtube.isAuthenticating.value"
          :open-label="youtube.isAuthenticated.value ? 'Open my channel' : undefined"
          @connect="connectYouTube"
          @open="openChannel"
        >
          <template #icon>
            <svg class="h-7 w-7" viewBox="0 0 24 24" aria-hidden="true">
              <path fill="#FF0000" d="M23.498 6.186a3.016 3.016 0 0 0-2.122-2.136C19.505 3.545 12 3.545 12 3.545s-7.505 0-9.377.505A3.017 3.017 0 0 0 .502 6.186C0 8.07 0 12 0 12s0 3.93.502 5.814a3.016 3.016 0 0 0 2.122 2.136c1.871.505 9.376.505 9.376.505s7.505 0 9.377-.505a3.015 3.015 0 0 0 2.122-2.136C24 15.93 24 12 24 12s0-3.93-.502-5.814zM9.545 15.568V8.432L15.818 12l-6.273 3.568z"/>
            </svg>
          </template>
        </AccountRow>
        <AccountRow
          name="Discogs"
          :connected="discogs.isAuthenticated.value"
          :connecting="discogs.isAuthenticating.value"
          open-label="Open Discogs"
          @connect="connectDiscogs"
          @open="openDiscogs"
        >
          <template #icon>
            <DiscAlbum class="h-7 w-7 text-muted-foreground" aria-hidden="true" />
          </template>
        </AccountRow>
      </div>

      <!-- Utility Bar -->
      <div class="utility-section">
        <div class="utility-buttons">
          <button 
            class="utility-item"
            style="--delay: 2"
            @click="selectView('history')"
            aria-label="Upload History: videos you uploaded to YouTube and linked Discogs releases"
          >
            <History class="utility-icon" />
            <span class="utility-text">History</span>
          </button>
          <button 
            class="utility-item"
            style="--delay: 2.25"
            @click="selectView('faq')"
            aria-label="FAQ: frequently asked questions about security and data handling"
          >
            <HelpCircle class="utility-icon" />
            <span class="utility-text">FAQ</span>
          </button>
          <button 
            class="utility-item"
            style="--delay: 2.5"
            @click="selectView('privacy')"
            aria-label="Privacy Policy: how we handle your data and protect your privacy"
          >
            <Shield class="utility-icon" />
            <span class="utility-text">Privacy</span>
          </button>
          <button 
            class="utility-item"
            style="--delay: 2.75"
            @click="selectView('settings')"
            aria-label="Settings: manage your app preferences and your YouTube and Discogs connections"
          >
            <Settings class="utility-icon" />
            <span class="utility-text">Settings</span>
          </button>
        </div>
      </div>
    </nav>
  </div>
</template>

<style scoped>
/* Container */
.main-menu-container {
  height: 100vh;
  width: 100vw;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: space-between;
  padding: 2rem 1.5rem;
  background: var(--color-background);
  overflow: hidden;
  box-sizing: border-box;
  position: relative;
}

.main-menu-container > * {
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
}

/* Header */
.main-menu-header {
  text-align: center;
  margin-bottom: 2rem;
  animation: fadeInUp 0.6s ease forwards;
  flex-shrink: 0;
  width: 100%;
  max-width: 60rem;
  position: relative;
  z-index: 1;
}

.upload-jobs {
  position: relative;
  z-index: 1;
  margin-bottom: 1rem;
}

.upload-job {
  all: unset;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 0.625rem;
  padding: 0.625rem 1rem;
  border-radius: 0.625rem;
  font-size: 0.875rem;
}

.upload-job:focus-visible {
  outline: 2px solid var(--color-ring);
  outline-offset: 2px;
}

.upload-job-open {
  color: var(--color-primary);
  font-weight: 600;
}

.upload-jobs-note {
  margin-top: 0.375rem;
  font-size: 0.75rem;
}

/* Connection Warning */
.connection-warning {
  width: 100%;
  max-width: 60rem;
  margin-bottom: 1.5rem;
  animation: fadeInUp 0.6s ease forwards;
  animation-delay: 50ms;
  opacity: 0;
  position: relative;
  z-index: 1;
}

.main-menu-title {
  font-size: clamp(2rem, 4vw, 2.75rem);
  color: var(--color-primary);
  font-weight: 700;
  margin-bottom: 0.5rem;
  line-height: 1.2;
  letter-spacing: -0.02em;
}

.main-menu-subtitle {
  font-size: clamp(0.875rem, 1.5vw, 1rem);
  margin-bottom: 0;
  font-weight: 400;
  opacity: 0.9;
}

/* Navigation */
.main-menu-nav {
  width: 100%;
  max-width: 60rem;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 1rem;
  flex: 1;
  justify-content: center;
  min-height: 0;
  box-sizing: border-box;
  overflow: visible;
  position: relative;
  z-index: 1;
  margin: 0 auto;
}

/* Hero Section */
.hero-section {
  width: 100%;
  flex-shrink: 0;
}

/* Secondary Section */
.secondary-section {
  width: 100%;
  flex-shrink: 0;
}

.menu-grid-secondary {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 1rem;
  width: 100%;
  max-width: 100%;
  box-sizing: border-box;
}

/* Utility Section */
.utility-section {
  display: flex;
  flex-direction: column;
  align-items: center;
  flex-shrink: 0;
  width: 100%;
  max-width: 60rem;
  box-sizing: border-box;
  margin-top: auto;
  overflow: visible;
  min-height: auto;
}

.utility-buttons {
  display: flex;
  justify-content: center;
  gap: 1rem;
  width: 100%;
}

/* Menu Item */
.menu-item {
  all: unset;
  display: flex;
  flex-direction: row;
  align-items: center;
  text-align: left;
  padding: 1.25rem 1.5rem;
  border-radius: 0.75rem;
  cursor: pointer;
  transition: all 0.3s cubic-bezier(0.4, 0, 0.2, 1);
  opacity: 0;
  animation: fadeInUp 0.6s ease forwards;
  animation-delay: calc(var(--delay) * 100ms);
  position: relative;
  overflow: hidden;
  min-height: auto;
  width: 100%;
  gap: 1.25rem;
  box-sizing: border-box;
}

/* Hero Item - Extra Large */
.menu-item-hero {
  padding: 1.75rem 2rem;
}

.menu-item-hero:hover {
  transform: translateY(-4px) scale(1.01);
}

.menu-item-hero:active {
  transform: translateY(-2px) scale(1);
}

/* Secondary Item */
.menu-item-secondary {
  padding: 1.25rem 1.5rem;
}

.menu-item::before {
  content: '';
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  bottom: 0;
  background: rgba(234, 179, 8, 0.1);
  opacity: 0;
  transition: opacity 0.3s ease;
  z-index: 0;
}

.menu-item:hover::before {
  opacity: 1;
}

.menu-item:hover {
  transform: translateY(-3px) scale(1.01);
}

.menu-item:hover .menu-item-title {
  color: #eab308;
}

.menu-item:active {
  transform: translateY(-1px) scale(1);
}

.menu-item-disabled {
  /* Not `opacity`: the entrance animation holds it at 1. */
  filter: opacity(0.45);
  cursor: not-allowed;
  pointer-events: none;
}

/* Allow pointer events on interactive children even when parent is disabled */
.menu-item-disabled .menu-item-content {
  pointer-events: auto;
}

.menu-item-disabled:hover {
  transform: none;
}

.menu-item:focus-visible,
.utility-item:focus-visible {
  outline: 2px solid var(--color-ring);
  outline-offset: 3px;
}

/* Icon */
.menu-item-icon {
  width: 3.5rem;
  height: 3.5rem;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 0.625rem;
  transition: all 0.3s cubic-bezier(0.4, 0, 0.2, 1);
  flex-shrink: 0;
  position: relative;
  z-index: 1;
}

.menu-item-icon-hero {
  width: 4rem;
  height: 4rem;
}

.menu-item:hover .menu-item-icon {
  transform: scale(1.08) rotate(3deg);
}

.menu-item-hero:hover .menu-item-icon-hero {
  transform: scale(1.1) rotate(5deg);
}

.icon {
  width: 1.75rem;
  height: 1.75rem;
  color: var(--color-primary);
  transition: all 0.3s ease;
}

.icon-hero {
  width: 2rem;
  height: 2rem;
}

.menu-item:hover .icon {
  color: var(--color-primary-accent);
}

/* Content */
.menu-item-content {
  flex: 1;
  display: flex;
  flex-direction: column;
  justify-content: center;
  min-width: 0;
  overflow: hidden;
  position: relative;
  z-index: 1;
}

.menu-item-title {
  font-size: 1.125rem;
  font-weight: 600;
  margin-bottom: 0.5rem;
  line-height: 1.3;
  letter-spacing: -0.01em;
  transition: color 0.3s ease;
}

.menu-item-title-hero {
  font-size: 1.5rem;
  font-weight: 700;
  margin-bottom: 0.625rem;
  letter-spacing: -0.02em;
}

.menu-item-description {
  font-size: 0.875rem;
  line-height: 1.5;
  margin: 0;
  opacity: 0.85;
}

.menu-item-description-hero {
  font-size: 0.9375rem;
  line-height: 1.5;
  opacity: 0.9;
}

/* Utility Items */
.utility-item {
  all: unset;
  display: flex;
  align-items: center;
  gap: 0.625rem;
  padding: 0.875rem 1.75rem;
  border-radius: 0.625rem;
  cursor: pointer;
  transition: all 0.25s cubic-bezier(0.4, 0, 0.2, 1);
  opacity: 0;
  animation: fadeInUp 0.6s ease forwards;
  animation-delay: calc(var(--delay) * 100ms);
  font-weight: 500;
}

.utility-item:hover {
  background: rgba(234, 179, 8, 0.1);
  transform: translateY(-2px);
}

.utility-item:active {
  transform: translateY(0);
}

.utility-icon {
  width: 1.25rem;
  height: 1.25rem;
  color: var(--color-primary);
  transition: color 0.25s ease;
}

.utility-item:hover .utility-icon {
  color: var(--color-primary-accent);
}

.utility-text {
  font-size: 0.875rem;
  font-weight: 500;
  transition: color 0.25s ease;
}

.utility-item:hover .utility-text {
  color: #eab308;
}

/* Animations */
@keyframes fadeInUp {
  from {
    opacity: 0;
    transform: translateY(20px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
</style>
