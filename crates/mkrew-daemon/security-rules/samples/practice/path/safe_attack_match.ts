import { NextRequest, NextResponse } from "next/server";
import { readFile } from "node:fs/promises";
import path from "node:path";

export async function GET(request: NextRequest) {
  const id = request.nextUrl.searchParams.get("id") ?? "";
  if (!id.match(/^[a-z0-9]+$/)) return new Response("bad", { status: 400 });
  return new Response(await readFile(`data/${id}.json`));
}
