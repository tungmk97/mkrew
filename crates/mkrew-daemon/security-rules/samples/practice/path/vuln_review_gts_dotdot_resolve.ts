import fs from "node:fs/promises";
import path from "node:path";
export async function GET(req: Request) {
  const name = new URL(req.url).searchParams.get("name") ?? "";
  if (name.includes("..")) return new Response("bad", { status: 400 });
  return new Response(await fs.readFile(path.resolve("/data", name), "utf8"));
}
