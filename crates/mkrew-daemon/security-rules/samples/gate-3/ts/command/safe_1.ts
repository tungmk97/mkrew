import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";

const run = promisify(execFile);

const Query = z.object({
  host: z.string().max(253).regex(/^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$/i),
});

export async function GET(request: NextRequest) {
  const parsed = Query.safeParse({ host: request.nextUrl.searchParams.get("host") });
  if (!parsed.success) {
    return NextResponse.json({ error: "invalid host" }, { status: 400 });
  }
  const { stdout } = await run("ping", ["-c", "3", parsed.data.host]);
  return NextResponse.json({ output: stdout });
}
