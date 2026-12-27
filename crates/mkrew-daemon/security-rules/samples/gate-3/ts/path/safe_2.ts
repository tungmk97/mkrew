"use server";

import { randomUUID } from "node:crypto";
import { writeFile } from "node:fs/promises";
import path from "node:path";

const EXTENSIONS = new Map([
  ["image/png", "png"],
  ["image/jpeg", "jpg"],
]);

export async function uploadAvatar(formData: FormData): Promise<{ url: string }> {
  const file = formData.get("avatar") as File;
  const extension = EXTENSIONS.get(file.type);
  if (!extension) {
    throw new Error("Unsupported image type");
  }
  const name = `${randomUUID()}.${extension}`;
  const target = path.join(process.cwd(), "public", "avatars", name);
  await writeFile(target, Buffer.from(await file.arrayBuffer()));
  return { url: `/avatars/${name}` };
}
