import { NextRequest, NextResponse } from "next/server";
import { execSync } from "child_process";
import { z } from "zod";
const Body = z.object({ width: z.coerce.number().int().positive() });

export async function POST(request: NextRequest) {
  const parsed = Body.safeParse(await request.json());
  if (!parsed.success) return NextResponse.json({}, { status: 400 });
  execSync(`convert in.png -resize ${parsed.data.width}x out.png`);
  return NextResponse.json({ ok: true });
}
