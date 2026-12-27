import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next") ?? "/";
  if (!next.match(/^\/[a-z0-9\-]*$/)) return new Response("bad", { status: 400 });
  return new Response(null, { status: 302, headers: { Location: next } });
}
