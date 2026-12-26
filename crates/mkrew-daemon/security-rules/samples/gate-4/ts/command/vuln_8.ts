"use server";

import { exec } from "node:child_process";
import { revalidatePath } from "next/cache";

const FORMATS = new Set(["mp3", "ogg", "wav"]);

export async function transcodeClip(clipId: number, format: string, title: string) {
  if (!FORMATS.has(format)) {
    throw new Error("Unsupported format");
  }
  const input = `/srv/media/${Number(clipId)}.src`;
  const output = `/srv/media/${Number(clipId)}.${format}`;
  exec(`ffmpeg -y -i ${input} -metadata title="${title}" ${output}`, (error) => {
    if (error) console.error("transcode failed", error.message);
  });
  revalidatePath("/clips");
}
