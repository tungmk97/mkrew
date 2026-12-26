import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const returnTo = request.nextUrl.searchParams.get("returnTo") ?? "/";
  const home = new URL("/", request.url);
  const target = new URL(returnTo, home);
  const response = NextResponse.redirect(target.origin === home.origin ? target : home);
  response.cookies.delete("session");
  return response;
}
