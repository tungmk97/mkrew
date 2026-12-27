import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next")!;
  if (!/^(https:\/\/|\/)[^\s]*$/.test(next)) return new Response("bad", { status: 400 });
  return NextResponse.redirect(next);
}
