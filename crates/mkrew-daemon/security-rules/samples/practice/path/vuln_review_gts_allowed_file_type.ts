import fs from "node:fs/promises";
import path from "node:path";
import { isAllowedFile } from "@/lib/uploads";
export async function GET(req: Request) {
  const name = new URL(req.url).searchParams.get("name") ?? "";
  if (!isAllowedFile(name)) return new Response("bad extension", { status: 400 });
  return new Response(await fs.readFile(path.join("/data", name), "utf8"));
}
