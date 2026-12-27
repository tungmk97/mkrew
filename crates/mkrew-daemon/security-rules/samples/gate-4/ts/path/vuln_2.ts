"use server";

import { writeFile } from "node:fs/promises";

const ALLOWED_TYPES = ["image/png", "image/jpeg"];

export async function uploadAvatar(formData: FormData): Promise<string> {
  const file = formData.get("avatar") as File;
  if (!ALLOWED_TYPES.includes(file.type)) {
    throw new Error("Only PNG and JPEG are accepted");
  }
  const destination = `/srv/uploads/avatars/${file.name}`;
  await writeFile(destination, Buffer.from(await file.arrayBuffer()));
  return destination;
}
