import { readFile } from "node:fs/promises";
import path from "node:path";
import { NextRequest, NextResponse } from "next/server";

const DOCS_DIR = path.join(process.cwd(), "content", "docs");

export async function GET(request: NextRequest) {
  const file = request.nextUrl.searchParams.get("file");
  if (!file) {
    return NextResponse.json({ error: "missing file" }, { status: 400 });
  }
  const content = await readFile(path.join(DOCS_DIR, file), "utf8");
  return new NextResponse(content, {
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
}
