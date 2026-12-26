import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
const Q = z.object({ region: z.enum(["eu", "us"]) });

export async function POST(request: NextRequest) {
  const parsed = Q.safeParse(await request.json());
  if (!parsed.success) return NextResponse.json({}, { status: 400 });
  return fetch(`https://${parsed.data.region}.api.example.com/status`);
}
