import { readFile } from "node:fs/promises";
import { join } from "node:path";
const cache = new Map<string, string>();
export async function GET(req: Request) {
  const name = new URL(req.url).searchParams.get("name") ?? "";
  if (!cache.has(name)) {
    cache.set(name, await readFile(join("/data", name), "utf8"));
  }
  return new Response(cache.get(name));
}
