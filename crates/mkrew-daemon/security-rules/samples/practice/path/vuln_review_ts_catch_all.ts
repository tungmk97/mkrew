import fs from "node:fs/promises";
import path from "node:path";

export async function GET(_req: Request, { params }: { params: Promise<{ path: string[] }> }) {
  const segments = (await params).path;
  const file = await fs.readFile(path.join(process.cwd(), "storage", ...segments));
  return new Response(new Uint8Array(file));
}
