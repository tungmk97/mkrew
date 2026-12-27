import { NextRequest, NextResponse } from "next/server";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { z } from "zod";
const Q = z.object({ id: z.string().uuid() });

export async function GET(request: NextRequest) {
  const parsed = Q.safeParse({ id: request.nextUrl.searchParams.get("id") });
  if (!parsed.success) return new Response("bad", { status: 400 });
  return new Response(await readFile(`data/${parsed.data.id}.json`));
}
