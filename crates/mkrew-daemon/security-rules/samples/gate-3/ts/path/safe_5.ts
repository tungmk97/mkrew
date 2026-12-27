import { LRUCache } from "lru-cache";
import { NextRequest, NextResponse } from "next/server";

type FileMeta = { size: number; checksum: string };

const cache = new LRUCache<string, FileMeta>({ max: 500 });

export function GET(request: NextRequest) {
  const path = request.nextUrl.searchParams.get("path") ?? "";
  const meta = cache.get(path);
  if (!meta) {
    return NextResponse.json({ error: "not cached" }, { status: 404 });
  }
  return NextResponse.json(meta);
}
