"use server";

import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { revalidatePath } from "next/cache";

const execFileAsync = promisify(execFile);

const TARGETS = {
  uploads: "/srv/app/uploads",
  invoices: "/srv/app/invoices",
} as const;

export async function createArchive(formData: FormData): Promise<void> {
  const key = formData.get("target") === "invoices" ? "invoices" : "uploads";
  const file = `/var/backups/${key}-${Date.now()}.tar.gz`;
  await execFileAsync("tar", ["-czf", file, TARGETS[key]]);
  revalidatePath("/admin/backups");
}
