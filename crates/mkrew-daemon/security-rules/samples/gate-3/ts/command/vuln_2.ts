"use server";

import { execSync } from "node:child_process";
import { revalidatePath } from "next/cache";

const BLOCKED = [";", "&&", "rm "];

export async function createArchive(formData: FormData): Promise<void> {
  const label = String(formData.get("label") ?? "");
  if (BLOCKED.some((token) => label.includes(token))) {
    throw new Error("Invalid label");
  }
  execSync(`tar -czf /var/backups/${label}.tar.gz /srv/app/uploads`);
  revalidatePath("/admin/backups");
}
