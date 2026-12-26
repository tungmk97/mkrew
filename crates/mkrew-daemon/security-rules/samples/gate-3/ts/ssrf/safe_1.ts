import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";

const Query = z.object({ id: z.string().regex(/^[a-zA-Z0-9_-]{1,40}$/) });

export async function GET(request: NextRequest) {
  const parsed = Query.safeParse({ id: request.nextUrl.searchParams.get("id") });
  if (!parsed.success) {
    return NextResponse.json({ error: "invalid id" }, { status: 400 });
  }
  const upstream = await fetch(`https://images.example.com/v1/${parsed.data.id}`, {
    redirect: "error",
  });
  return new NextResponse(upstream.body, {
    status: upstream.status,
    headers: { "Content-Type": "image/jpeg" },
  });
}
