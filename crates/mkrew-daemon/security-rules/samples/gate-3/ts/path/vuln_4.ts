import { createReadStream } from "node:fs";
import path from "node:path";
import { Readable } from "node:stream";

const EXPORT_ROOT = "/var/data/exports";

export async function GET(_req: Request, { params }: { params: Promise<{ name: string }> }) {
  const { name } = await params;
  const fullPath = `${EXPORT_ROOT}/${decodeURIComponent(name)}`;
  if (!fullPath.startsWith(EXPORT_ROOT)) {
    return new Response("Forbidden", { status: 403 });
  }
  const stream = Readable.toWeb(createReadStream(fullPath)) as ReadableStream;
  return new Response(stream, {
    headers: {
      "Content-Type": "application/octet-stream",
      "Content-Disposition": `attachment; filename="${path.basename(fullPath)}"`,
    },
  });
}
