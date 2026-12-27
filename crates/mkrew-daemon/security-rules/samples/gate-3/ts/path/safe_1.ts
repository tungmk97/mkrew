import { readFile } from "node:fs/promises";
import path from "node:path";
import { NextRequest, NextResponse } from "next/server";

const DOCS_DIR = path.resolve(process.cwd(), "content", "docs");

export async function GET(request: NextRequest) {
  const file = request.nextUrl.searchParams.get("file") ?? "index.md";
  const target = path.resolve(DOCS_DIR, file);
  if (!target.startsWith(DOCS_DIR + path.sep)) {
    return NextResponse.json({ error: "forbidden" }, { status: 403 });
  }
  const content = await readFile(target, "utf8");
  return new NextResponse(content, {
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
}
