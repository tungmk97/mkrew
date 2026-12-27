import { createReadStream, existsSync } from "node:fs";
import path from "node:path";
import { Readable } from "node:stream";
import { NextRequest, NextResponse } from "next/server";

const LOG_DIR = "/var/log/app";

export async function GET(request: NextRequest) {
  const file = request.nextUrl.searchParams.get("file") ?? "current.log";
  if (path.extname(file) !== ".log" && !file.includes(".log")) {
    return NextResponse.json({ error: "only logs" }, { status: 400 });
  }
  const full = path.resolve(LOG_DIR, file);
  if (!existsSync(full)) {
    return NextResponse.json({ error: "missing" }, { status: 404 });
  }
  const stream = Readable.toWeb(createReadStream(full)) as ReadableStream;
  return new NextResponse(stream, { headers: { "Content-Type": "application/octet-stream" } });
}
