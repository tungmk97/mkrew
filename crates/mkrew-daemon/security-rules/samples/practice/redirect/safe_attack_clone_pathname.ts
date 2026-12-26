import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const url = request.nextUrl.clone();
  url.pathname = request.nextUrl.searchParams.get("next") ?? "/";
  return NextResponse.redirect(url);
}
