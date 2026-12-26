"use server";
import { randomUUID } from "node:crypto";
import { writeFile } from "node:fs/promises";
import path from "node:path";

export async function upload(formData: FormData) {
  const file = formData.get("file") as File;
  const name = `${randomUUID()}${path.extname(file.name)}`;
  await writeFile(path.join("uploads", name), Buffer.from(await file.arrayBuffer()));
}
