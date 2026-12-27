import { NextRequest, NextResponse } from "next/server";
import { readFile } from "node:fs/promises";
import path from "node:path";

export async function GET(request: NextRequest) {
  const file = request.nextUrl.searchParams.get("file") ?? "";
  const root = path.resolve("docs");
  let target = path.resolve(root, file);
  if (!target.startsWith(root + path.sep)) return new Response("bad", { status: 400 });
  return new Response(await readFile(target));
}
