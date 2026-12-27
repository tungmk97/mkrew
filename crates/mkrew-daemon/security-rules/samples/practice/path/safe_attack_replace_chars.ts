"use server";
import { writeFile } from "node:fs/promises";

export async function upload(formData: FormData) {
  const file = formData.get("file") as File;
  const name = file.name.replace(/[^a-zA-Z0-9._-]/g, "_");
  await writeFile(`uploads/${Date.now()}-${name}`, Buffer.from(await file.arrayBuffer()));
}
