import { NextRequest, NextResponse } from "next/server";
import { readFile } from "node:fs/promises";
import path from "node:path";

export async function GET(request: NextRequest) {
  const file = request.nextUrl.searchParams.get("file")!;
  if (!/^[^\0]+$/.test(file)) return new Response("bad", { status: 400 });
  return new Response(await readFile(path.join("docs", file)));
}
