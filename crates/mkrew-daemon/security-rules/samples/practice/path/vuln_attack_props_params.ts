import { NextRequest, NextResponse } from "next/server";
import { readFile } from "node:fs/promises";
import path from "node:path";

export async function GET(request: NextRequest, props: { params: Promise<{ slug: string[] }> }) {
  const { slug } = await props.params;
  return new Response(await readFile(path.join("docs", ...slug)));
}
