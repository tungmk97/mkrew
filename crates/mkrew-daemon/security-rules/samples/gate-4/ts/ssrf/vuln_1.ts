import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const url = request.nextUrl.searchParams.get("url");
  if (!url) {
    return NextResponse.json({ error: "url required" }, { status: 400 });
  }
  const upstream = await fetch(url);
  const body = await upstream.text();
  return NextResponse.json({ status: upstream.status, body });
}
