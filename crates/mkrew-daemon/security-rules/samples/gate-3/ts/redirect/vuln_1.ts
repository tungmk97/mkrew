import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next") ?? "/";
  if (!request.cookies.has("session")) {
    return NextResponse.json({ error: "unauthorized" }, { status: 401 });
  }
  const response = NextResponse.redirect(new URL(next, request.url));
  response.cookies.set("seen_welcome", "1", { httpOnly: true });
  return response;
}
