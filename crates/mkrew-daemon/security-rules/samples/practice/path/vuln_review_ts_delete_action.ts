"use server";
import { unlink } from "node:fs/promises";
import path from "node:path";
import { revalidatePath } from "next/cache";

export async function deleteImage(filename: string) {
  const target = path.join("./public/images", filename);
  await unlink(target);
  revalidatePath("/gallery");
}
