import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { withTimeout, THUMBNAIL_TIMEOUT_MS } from "../lib/tauri-timeout";

export function useVideoThumbnails() {
  const thumbnails = ref<Map<string, string>>(new Map());

  const generate = async (videoPath: string) => {
    if (thumbnails.value.has(videoPath)) {
      return; // Already cached
    }
    
    try {
      const thumbnailDataUrl = await withTimeout(
        invoke<string>("generate_video_thumbnail", { videoPath }),
        THUMBNAIL_TIMEOUT_MS,
        "Loading video thumbnail timed out"
      );
      thumbnails.value = new Map(thumbnails.value).set(videoPath, thumbnailDataUrl);
    } catch (err) {
      console.error("Failed to generate video thumbnail:", err);
    }
  };

  const get = (videoPath: string) => thumbnails.value.get(videoPath) ?? null;
  const clear = () => thumbnails.value.clear();

  return {
    thumbnails,
    generate,
    get,
    clear
  };
}
