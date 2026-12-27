import { NextRequest, NextResponse } from "next/server";

const SESSION_COOKIE = "session";

export async function GET(request: NextRequest) {
  const returnTo = request.nextUrl.searchParams.get("returnTo") ?? "/";
  const response = NextResponse.redirect(new URL(returnTo, request.url));
  response.cookies.delete(SESSION_COOKIE);
  return response;
}
