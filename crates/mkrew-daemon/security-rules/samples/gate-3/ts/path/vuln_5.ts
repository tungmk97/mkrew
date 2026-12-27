"use server";

import { unlink } from "node:fs/promises";
import path from "node:path";
import { revalidatePath } from "next/cache";

const UPLOADS = path.resolve("storage/uploads");

function stripParent(name: string): string {
  return name.replace("../", "");
}

export async function deleteAttachment(formData: FormData) {
  const name = stripParent(String(formData.get("name")));
  await unlink(path.join(UPLOADS, name));
  revalidatePath("/attachments");
}
