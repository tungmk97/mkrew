import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next") ?? "/";
  const target = new URL(next, request.nextUrl.origin);
  const destination = target.origin === request.nextUrl.origin ? target : new URL("/", request.url);
  const response = NextResponse.redirect(destination);
  response.cookies.set("seen_welcome", "1", { httpOnly: true });
  return response;
}
