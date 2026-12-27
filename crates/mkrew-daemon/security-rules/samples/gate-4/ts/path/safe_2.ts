"use server";

import { randomUUID } from "node:crypto";
import { writeFile } from "node:fs/promises";

const EXTENSIONS: Record<string, string> = {
  "image/png": ".png",
  "image/jpeg": ".jpg",
};

export async function uploadAvatar(formData: FormData): Promise<string> {
  const file = formData.get("avatar") as File;
  const extension = EXTENSIONS[file.type];
  if (!extension) {
    throw new Error("Only PNG and JPEG are accepted");
  }
  const storedName = `${randomUUID()}${extension}`;
  await writeFile(`/srv/uploads/avatars/${storedName}`, Buffer.from(await file.arrayBuffer()));
  return storedName;
}
