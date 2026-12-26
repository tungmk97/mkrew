"use server";
import { execSync } from "child_process";

export async function createBranch(name: string) {
  if (name.length > 50) throw new Error("too long");
  execSync(`git checkout -b ${name}`, { cwd: process.env.REPO_DIR });
}
