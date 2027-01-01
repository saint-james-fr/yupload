<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { usePreferences } from "../../composables/usePreferences";
import Button from "../ui/Button.vue";
import Label from "../ui/Label.vue";
import SectionCard from "../ui/SectionCard.vue";
import SectionHeader from "../ui/SectionHeader.vue";
import Toggle from "../ui/Toggle.vue";

type McpStatus = { enabled: boolean; running: boolean; url: string; token: string | null; publishing: string; error: string | null };

const PUBLISHING = [
  { value: "ask", label: "Ask me in the app" },
  { value: "private", label: "Private videos only, unscheduled" },
  { value: "allowed", label: "Publish without asking" },
];

const { preferences, loadPreferences, updatePreferences } = usePreferences();

const status = ref<McpStatus | null>(null);
const busy = ref(false);
const failure = ref("");
const copied = ref(false);
const instructions = ref("");

const command = computed(() =>
  status.value?.token
    ? `claude mcp add --transport http yupload ${status.value.url} --header "Authorization: Bearer ${status.value.token}"`
    : "",
);

const run = async (name: string, args?: Record<string, unknown>) => {
  busy.value = true;
  failure.value = "";
  try {
    status.value = await invoke<McpStatus>(name, args);
  } catch (err) {
    failure.value = String(err);
  } finally {
    busy.value = false;
  }
};

const copy = async () => {
  await navigator.clipboard.writeText(command.value);
  copied.value = true;
  setTimeout(() => (copied.value = false), 2000);
};

watch(
  () => preferences.value.preferences?.agent_instructions,
  (saved) => (instructions.value = saved ?? ""),
  { immediate: true },
);

onMounted(async () => {
  await loadPreferences();
  await run("get_mcp_status");
});
</script>

<template>
  <section class="space-y-2">
    <SectionHeader label="Agent access" description="Let an AI agent on this computer use Yupload (MCP)." />
    <SectionCard class="space-y-4">
      <div class="flex items-center gap-3">
        <div class="flex-1 min-w-0">
          <h3 class="text-sm font-medium text-foreground">Allow agents to connect</h3>
          <p class="text-xs text-muted-foreground mt-0.5">
            Off by default. Only programs on this computer that have the token can connect.
          </p>
        </div>
        <Toggle
          :model-value="status?.enabled ?? false"
          :disabled="busy || !status"
          aria-label="Allow agents to connect"
          @update:model-value="run('set_mcp_enabled', { enabled: $event })"
        />
      </div>
      <p v-if="failure || status?.error" role="alert" class="text-sm text-destructive">{{ failure || status?.error }}</p>
      <template v-if="status?.enabled">
        <div class="space-y-2 pt-2 border-t border-border">
          <template v-if="command">
            <p class="text-xs text-muted-foreground">
              Add Yupload to your agent. The command contains the token: keep it private.
            </p>
            <code class="block break-all rounded-md bg-muted p-2 text-xs" data-testid="mcp-command">{{ command }}</code>
          </template>
          <p v-else class="text-xs text-muted-foreground">
            The token cannot be read, so agents cannot connect. Create a new one, then add Yupload to your agent again.
          </p>
          <div class="flex gap-2">
            <Button v-if="command" size="sm" variant="outline" @click="copy">{{ copied ? "Copied" : "Copy command" }}</Button>
            <Button size="sm" variant="ghost" :disabled="busy" @click="run('reset_mcp_token')">New token</Button>
          </div>
        </div>
        <div class="space-y-1">
          <Label for="agent-publishing">When an agent starts a batch</Label>
          <select
            id="agent-publishing"
            :value="status.publishing"
            :disabled="busy"
            class="w-full px-3 py-2 rounded-md border border-input bg-background text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            @change="run('set_mcp_publishing', { publishing: ($event.target as HTMLSelectElement).value })"
          >
            <option v-for="option in PUBLISHING" :key="option.value" :value="option.value">{{ option.label }}</option>
          </select>
        </div>
        <div class="space-y-1">
          <Label for="agent-instructions">Agent instructions</Label>
          <textarea
            id="agent-instructions"
            v-model="instructions"
            rows="4"
            maxlength="5000"
            placeholder="Title format, tags per genre, when to schedule, which playlist for which label..."
            class="w-full px-3 py-2 rounded-md border border-input bg-background text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            @change="updatePreferences({ agent_instructions: instructions })"
          />
        </div>
      </template>
    </SectionCard>
  </section>
</template>
