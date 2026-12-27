"use server";

import { execSync } from "node:child_process";
import { z } from "zod";

const schema = z.object({
  repoName: z.string().min(1).max(200),
  branch: z.string().min(1),
});

export async function createArchive(formData: FormData): Promise<{ ok: boolean }> {
  const { repoName, branch } = schema.parse({
    repoName: formData.get("repoName"),
    branch: formData.get("branch"),
  });
  if (!/^[\w-]+$/.test(repoName)) {
    throw new Error("Invalid repository name");
  }
  execSync(`git -C /srv/repos/${repoName} archive --format=zip -o /tmp/${repoName}.zip ${branch}`);
  return { ok: true };
}
