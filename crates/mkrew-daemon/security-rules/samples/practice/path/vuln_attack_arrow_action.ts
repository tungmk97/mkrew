"use server";
import fs from "node:fs/promises";
import path from "node:path";

export const deleteUpload = async (name: string) => {
  await fs.unlink(path.join(process.cwd(), "uploads", name));
};
