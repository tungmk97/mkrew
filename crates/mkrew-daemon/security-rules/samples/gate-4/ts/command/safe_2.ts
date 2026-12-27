"use server";

import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { z } from "zod";

const execFileAsync = promisify(execFile);

const schema = z.object({
  clipId: z.string().uuid(),
  title: z.string().max(120),
});

export async function tagClip(formData: FormData): Promise<void> {
  const { clipId, title } = schema.parse(Object.fromEntries(formData));
  await execFileAsync("ffmpeg", [
    "-y",
    "-i",
    `/srv/media/${clipId}.mp3`,
    "-metadata",
    `title=${title}`,
    `/srv/media/${clipId}.tagged.mp3`,
  ]);
}
