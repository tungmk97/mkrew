"use server";

import { writeFile } from "node:fs/promises";
import path from "node:path";

const ALLOWED = [".png", ".jpg", ".webp"];

export async function uploadAvatar(formData: FormData): Promise<{ url: string }> {
  const file = formData.get("avatar") as File;
  const extension = path.extname(file.name).toLowerCase();
  if (!ALLOWED.includes(extension)) {
    throw new Error("Unsupported image type");
  }
  const target = path.join(process.cwd(), "public", "avatars", file.name);
  await writeFile(target, Buffer.from(await file.arrayBuffer()));
  return { url: `/avatars/${encodeURIComponent(file.name)}` };
}
