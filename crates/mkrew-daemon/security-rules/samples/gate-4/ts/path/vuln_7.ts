"use server";

import fs from "node:fs/promises";
import path from "node:path";

const TEMPLATE_ROOT = path.resolve("data/templates");

export async function saveTemplate(name: string, body: string) {
  const target = path.resolve(TEMPLATE_ROOT, name);
  await fs.writeFile(target, body, "utf8");
  if (!target.startsWith(TEMPLATE_ROOT + path.sep)) {
    throw new Error("Template must stay in the template folder");
  }
  return { saved: path.basename(target) };
}
