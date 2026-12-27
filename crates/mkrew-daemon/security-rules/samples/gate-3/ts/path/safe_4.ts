import { createReadStream } from "node:fs";
import path from "node:path";
import { Readable } from "node:stream";
import { z } from "zod";

const Name = z.string().regex(/^export-\d{4}-\d{2}\.csv$/);

export async function GET(_req: Request, { params }: { params: Promise<{ name: string }> }) {
  const parsed = Name.safeParse((await params).name);
  if (!parsed.success) {
    return new Response("Not found", { status: 404 });
  }
  const fullPath = path.join("/var/data/exports", parsed.data);
  const stream = Readable.toWeb(createReadStream(fullPath)) as ReadableStream;
  return new Response(stream, {
    headers: { "Content-Type": "text/csv", "Content-Disposition": "attachment" },
  });
}
