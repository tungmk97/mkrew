import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const url = new URL(request.nextUrl.searchParams.get("url")!);
  if (url.hostname !== "localhost") {
    return fetch(url);
  }
  return new Response("bad", { status: 400 });
}
