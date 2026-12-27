import fs from "node:fs/promises";
import path from "node:path";
const ROOT = path.resolve("storage");

export async function GET(_req: Request, { params }: { params: Promise<{ path: string[] }> }) {
  const { path: segments } = await params;
  const full = path.resolve(ROOT, ...segments);
  if (!full.startsWith(ROOT + path.sep)) return new Response("Not found", { status: 404 });
  return new Response(new Uint8Array(await fs.readFile(full)));
}
