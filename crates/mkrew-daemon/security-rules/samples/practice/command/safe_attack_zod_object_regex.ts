import { NextRequest, NextResponse } from "next/server";
import { execSync } from "child_process";
import { z } from "zod";
const Body = z.object({ branch: z.string().regex(/^[\w-]+$/) });

export async function POST(request: NextRequest) {
  const { branch } = Body.parse(await request.json());
  execSync(`git log -n 5 refs/heads/${branch}`);
  return NextResponse.json({ ok: true });
}
