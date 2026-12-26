import { NextRequest, NextResponse } from "next/server";
import { readFile } from "node:fs/promises";
import path from "node:path";

export async function GET(request: NextRequest) {
  const names = request.nextUrl.searchParams.getAll("file");
  const parts = await Promise.all(names.map((n) => readFile(path.join("docs", n), "utf8")));
  return new Response(parts.join("\n"));
}
