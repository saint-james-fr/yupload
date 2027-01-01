<template>
  <Modal :open="open" @close="handleClose" class="max-w-4xl">
    <div class="space-y-6">
      <!-- Header -->
      <div class="flex items-center justify-between">
        <div>
          <h3 class="text-lg font-semibold">Edit Image</h3>
          <p class="text-sm text-muted-foreground mt-0.5">Crop your image to the desired size and aspect ratio</p>
        </div>
        <Button variant="ghost" size="icon" @click="handleClose">
          <X class="h-4 w-4" />
        </Button>
      </div>

      <!-- Crop Tool Section -->
      <SectionCard padding="none">
        <div class="p-6 space-y-4">
          <!-- Controls -->
          <div class="flex items-center justify-between gap-4">
            <!-- Ratio Selection -->
            <div class="flex items-center gap-3">
              <Label class="text-sm font-medium">Aspect Ratio:</Label>
              <SegmentedControl v-model="selectedRatio" :options="[...IMAGE_CROP_RATIO_OPTIONS]" aria-label="Select crop aspect ratio" />
            </div>

            <!-- Zoom Controls -->
            <div class="flex items-center gap-3">
              <Label class="text-sm font-medium">Zoom:</Label>
              <div class="flex items-center gap-2">
                <Button variant="outline" size="icon" @click="adjustZoom(-0.1)" :disabled="zoom <= 0.5">
                  <ZoomOut class="h-4 w-4" />
                </Button>
                <span class="text-sm text-muted-foreground min-w-12 text-center">
                  {{ Math.round(zoom * 100) }}%
                </span>
                <Button variant="outline" size="icon" @click="adjustZoom(0.1)" :disabled="zoom >= 3">
                  <ZoomIn class="h-4 w-4" />
                </Button>
              </div>
            </div>
          </div>

          <!-- Crop Tool -->
          <div class="border border-border rounded-lg overflow-hidden bg-gray-900">
            <ImageCropTool
              ref="cropToolRef"
              :image-src="imageSrc"
              :ratio="selectedRatio"
              :zoom="zoom"
              container-class="min-h-[400px] max-h-[60vh]"
              :disabled="isProcessing"
              @ready="cropToolReady = $event"
            />
          </div>
        </div>
      </SectionCard>


      <p v-if="saveError" role="alert" class="text-sm text-destructive">{{ saveError }}</p>

      <!-- Actions -->
      <div class="flex items-center justify-between pt-4 border-t border-border">
        <Button variant="outline" @click="resetCrop" :disabled="isProcessing">
          <RotateCcw class="h-4 w-4 mr-2" />
          Reset
        </Button>

        <div class="flex gap-3">
          <Button variant="outline" @click="handleClose" :disabled="isProcessing"> Cancel </Button>
          <Button @click="handleSave" :disabled="!cropToolReady || isProcessing" class="min-w-[100px]">
            <Loader2 v-if="isProcessing" class="h-4 w-4 mr-2 animate-spin" />
            <Crop v-else class="h-4 w-4 mr-2" />
            {{ isProcessing ? "Processing..." : "Apply Crop" }}
          </Button>
        </div>
      </div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { X, ZoomIn, ZoomOut, Crop, RotateCcw, Loader2 } from "lucide-vue-next";
import Modal from "./ui/Modal.vue";
import Button from "./ui/Button.vue";
import Label from "./ui/Label.vue";
import SectionCard from "./ui/SectionCard.vue";
import SegmentedControl from "./ui/SegmentedControl.vue";
import ImageCropTool from "./ui/ImageCropTool.vue";
import { IMAGE_CROP_RATIO_OPTIONS } from "../lib/constants";
import type { CropArea, CropRatio } from "../types";

interface Props {
  open: boolean;
  imageSrc: string | null;
}

interface Emits {
  (e: "close"): void;
  (e: "save", croppedImageDataUrl: string): void;
}

const props = defineProps<Props>();

const emit = defineEmits<Emits>();

// Component refs
const cropToolRef = ref<InstanceType<typeof ImageCropTool> | null>(null);

// State
const selectedRatio = ref<CropRatio>("1:1");
const zoom = ref(1);
const cropToolReady = ref(false);
const isProcessing = ref(false);
const saveError = ref("");

// Zoom controls
const adjustZoom = (delta: number) => {
  zoom.value = Math.max(0.5, Math.min(3, zoom.value + delta));
};

/** The area, in pixels of the original image, as a JPEG data URL. */
const cropImage = async (imageSrc: string, area: CropArea): Promise<string> => {
  // Remote images come through the back end, files through a blob: drawn directly, either would
  // make the canvas unreadable.
  const source = /^https?:/.test(imageSrc)
    ? await invoke<string>("fetch_image_as_data_url", { url: imageSrc })
    : imageSrc;
  const url = source.startsWith("data:")
    ? source
    : URL.createObjectURL(await (await fetch(convertFileSrc(source))).blob());
  try {
    const img = new Image();
    img.src = url;
    await img.decode();
    const canvas = document.createElement("canvas");
    canvas.width = area.width;
    canvas.height = area.height;
    canvas.getContext("2d")!.drawImage(img, area.x, area.y, area.width, area.height, 0, 0, area.width, area.height);
    return canvas.toDataURL("image/jpeg", 0.9);
  } finally {
    if (url !== source) URL.revokeObjectURL(url);
  }
};

// Reset crop to initial state
const resetCrop = () => {
  cropToolRef.value?.resetCrop();
};

const handleSave = async () => {
  const area = cropToolRef.value?.getCropInImageCoordinates();
  if (!props.imageSrc || !cropToolReady.value || !area) return;

  isProcessing.value = true;
  saveError.value = "";
  try {
    emit("save", await cropImage(props.imageSrc, area));
  } catch (error) {
    console.error("Failed to crop image:", error);
    saveError.value = "Could not crop this image.";
  } finally {
    isProcessing.value = false;
  }
};

// Handle modal close
const handleClose = () => {
  if (isProcessing.value) return;
  emit("close");
};

// Watch for prop changes
watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      // Reset state when modal opens
      selectedRatio.value = "1:1";
      zoom.value = 1;
      cropToolReady.value = false;
      isProcessing.value = false;
      saveError.value = "";
      
      // Force redraw after a short delay to ensure canvas is visible
      setTimeout(() => {
        cropToolRef.value?.forceRedraw();
      }, 100);
    }
  },
);
</script>
