<script setup lang="ts">
import { Shield, Database, Wifi, Play, Settings as SettingsIcon } from "lucide-vue-next";
import PageContainer from "../components/layout/PageContainer.vue";
import PageHeader from "../components/layout/PageHeader.vue";
import SectionHeader from "../components/ui/SectionHeader.vue";
import SectionCard from "../components/ui/SectionCard.vue";
import Collapsible from "../components/ui/Collapsible.vue";

const emit = defineEmits<{
  (e: "back"): void;
}>();

const sections = [
  {
    label: "How to Use",
    description: "Getting started and using the app's main features",
    icon: Play,
    iconClass: "bg-primary/10 border-primary/20 text-primary",
    title: "Quick start guide",
    subtitle: "Learn how to use the main features effectively",
    faqs: [
      {
        question: "How do I create and upload videos to YouTube?",
        answer: "Use the main 'Create Videos & Upload to YouTube' option. First connect your YouTube account, then select your audio files, assign images (from files, URLs, or Discogs), choose your settings, and the app will create videos and upload them automatically with metadata."
      },
      {
        question: "What's the difference between the upload options?",
        answer: "The main option creates videos from audio files and uploads them. 'Upload Existing Videos' is for when you already have video files ready and just want to upload them to YouTube with Discogs metadata."
      },
      {
        question: "How do I normalize my audio files?",
        answer: "You can do it during the upload process or under the 'Audio Tools' option to bring each track's peak to −1 dBTP with a single gain, without compression or limiting."
      },
      {
        question: "How does Discogs integration work?",
        answer: "Connect your Discogs account to search for release information. Linking a release to a video fills in its description and tags; what you wrote yourself is kept, and the title stays yours. You can also use Discogs artwork as video images during creation."
      },
      {
        question: "Where do my processed files go?",
        answer: "You choose the output folder for each operation. The app remembers your last used folders and you can set a preferred default path in Settings. Your original files are never modified."
      },
      {
        question: "Can an AI agent use Yupload for me?",
        answer: "Yes, if you allow it in Settings, under Agent access. The agent connects through MCP from this computer only, with a token. It can read your preferences, your upload history, your Discogs lists, and the names and tags of the files in the folders it is pointed to. It can change your preferences, normalize audio files into a folder, prepare batches and follow them. By default you approve each batch in the app before it is published. It never sees your YouTube or Discogs credentials and cannot clear your data. What the agent reads goes wherever that agent sends it: that is between you and its maker."
      },
      {
        question: "Can I track my uploads?",
        answer: "Yes! The Upload History shows all your YouTube uploads with their processing status, links to the videos, and any linked Discogs releases. You can search and filter your history."
      },
      {
        question: "Why are my links truncated and not clickable?",
        answer: "YouTube makes links in a description clickable only for channels with access to advanced features (see \"Sharing links with your audiences\" in YouTube Help). Start each link with \"http://\" or \"https://\"."
      }
    ],
  },
  {
    label: "Settings & Configuration",
    description: "Customizing defaults for video creation and uploads",
    icon: SettingsIcon,
    iconClass: "bg-orange-500/10 border-orange-500/20 text-orange-500",
    title: "Personalize your workflow",
    subtitle: "Set defaults to speed up video creation and uploads",
    faqs: [
      {
        question: "What video creation settings can I configure?",
        answer: "You can set default image styles (Automatic, Fit 16:9, Custom background, Background-only), fit modes (contain/cover), and choose your favorite predefined backgrounds. You can also enable audio normalization by default and set high-pass filtering preferences."
      },
      {
        question: "What YouTube upload defaults can I set?",
        answer: "Configure default privacy settings (public, private, unlisted, draft), video categories, playlists for auto-assignment, and enable desktop notifications when uploads complete. Scheduling is set for each video when you prepare the upload."
      },
      {
        question: "How do I manage output folders?",
        answer: "Set a preferred folder for audio and one for videos in Settings. Without one, the app remembers your last used folders for each feature, and you can always override the default when needed."
      },
      {
        question: "Can I customize description templates?",
        answer: "Yes! Build reusable description templates using Discogs tags like artist, release year, label, catalog number, genres, and styles. Mix these with your own custom text to create consistent video descriptions."
      },
      {
        question: "What audio processing defaults are available?",
        answer: "Enable audio normalization by default during video creation, set the high-pass filter (30Hz) to be on by default, and, in Audio Tools, choose between keeping the original file name and adding \"-normalized\". Your original files are never overwritten."
      },
      {
        question: "How do I manage my connected accounts?",
        answer: "View and disconnect your YouTube and Discogs accounts anytime from Settings. You can see connection status, re-authenticate if needed, and completely clear all app data to reset everything to defaults."
      }
    ],
  },
  {
    label: "Security & Privacy",
    description: "How we protect your data and ensure your privacy",
    icon: Shield,
    iconClass: "bg-green-500/10 border-green-500/20 text-green-500",
    title: "Your data stays on your device",
    subtitle: "Local processing, no external data collection",
    faqs: [
      {
        question: "How secure is my data?",
        answer: "All your data is stored locally on your device. We don't collect, store, or transmit any personal information to our servers. Your files and their details leave your computer only when you upload a video to YouTube, search Discogs, or let an AI agent connect to the app."
      },
      {
        question: "What data does the app access?",
        answer: "The app only accesses files and folders you select, or that an agent you allowed points it to. It reads audio metadata from your files, processes images you choose, and connects to YouTube and Discogs APIs only when you authenticate and authorize these connections."
      },
      {
        question: "Are my YouTube and Discogs credentials safe?",
        answer: "Yes. You sign in on the YouTube and Discogs websites (OAuth), so the app never sees your passwords. Authentication tokens are stored securely on your device and can be revoked at any time from your YouTube or Discogs account settings."
      },
      {
        question: "Can you see my uploaded videos?",
        answer: "No. The app uploads directly to YouTube using your authenticated connection. We have no access to your YouTube account, videos, or any data you upload. All communication happens directly between your device and YouTube's servers."
      }
    ],
  },
  {
    label: "Data Practices",
    description: "How your files and information are handled",
    icon: Database,
    iconClass: "bg-blue-500/10 border-blue-500/20 text-blue-500",
    title: "Local storage only",
    subtitle: "All data remains under your control",
    faqs: [
      {
        question: "What happens to my files?",
        answer: "Your original files remain untouched. The app creates copies for processing (video creation, audio normalization) in your chosen output folders. You can delete these processed files at any time."
      },
      {
        question: "Is my upload history private?",
        answer: "Yes. Your upload history is stored locally on your device only. It helps you track your uploads and their processing status, and the app sends it nowhere. An AI agent can read it if you allow agents in Settings."
      },
      {
        question: "Do you track my usage?",
        answer: "No. We don't collect analytics, usage statistics, or any telemetry data. The only connections are the ones listed under Technical Details."
      },
      {
        question: "Can I delete all my data?",
        answer: "Yes. \"Clear all data\" in Settings removes your preferences, history, sign-in tokens, imported backgrounds, logs and temporary files. Videos on YouTube and files in your own folders stay."
      }
    ],
  },
  {
    label: "Technical Details",
    description: "How the app works under the hood",
    icon: Wifi,
    iconClass: "bg-purple-500/10 border-purple-500/20 text-purple-500",
    title: "Minimal network usage",
    subtitle: "Only connects for what you ask it to do",
    faqs: [
      {
        question: "Where are my settings stored?",
        answer: "Settings, preferences and upload history are stored in a file on your device, in your user account. Your YouTube and Discogs sign-in tokens are encrypted in that file, with a key kept in your system's keychain (macOS Keychain or Windows Credential Manager)."
      },
      {
        question: "What network connections does the app make?",
        answer: "YouTube and Discogs, when you are connected and use them. An image you give by its address is downloaded from the website it is on. If you allow AI agents, the app also listens on this computer only, never on your network."
      },
      {
        question: "How does audio processing work?",
        answer: "Audio normalization is performed locally using FFmpeg. Your audio files are processed entirely on your device - no audio data is sent to external servers."
      }
    ],
  },
];
</script>

<template>
  <PageContainer>
    <PageHeader
      title="Frequently Asked Questions"
      description="Common questions about security, privacy, and how your data is handled"
      @back="emit('back')"
    />

    <div class="space-y-8">
      <section v-for="section in sections" :key="section.label" class="space-y-2">
        <SectionHeader :label="section.label" :description="section.description" />
        <SectionCard>
          <div class="space-y-4">
            <div class="flex items-center gap-3 mb-6">
              <div :class="['flex items-center justify-center w-10 h-10 rounded-lg border', section.iconClass]">
                <component :is="section.icon" class="h-5 w-5" />
              </div>
              <div>
                <h3 class="text-sm font-semibold text-foreground">{{ section.title }}</h3>
                <p class="text-xs text-muted-foreground mt-0.5">{{ section.subtitle }}</p>
              </div>
            </div>

            <div class="space-y-3">
              <Collapsible
                v-for="faq in section.faqs"
                :key="faq.question"
                :label="faq.question"
                class="border border-border rounded-lg"
              >
                <p class="text-sm text-foreground leading-relaxed">{{ faq.answer }}</p>
              </Collapsible>
            </div>
          </div>
        </SectionCard>
      </section>
    </div>
  </PageContainer>
</template>
