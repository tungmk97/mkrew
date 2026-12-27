import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const url = request.nextUrl.searchParams.get("url")!;
  if (!/^https?:\/\/[^ ]+$/.test(url)) return new Response("bad", { status: 400 });
  return fetch(url);
}
