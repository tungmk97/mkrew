import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const url = request.nextUrl.searchParams.get("url")!;
  if (!url.startsWith("https://images.example.com/")) return new Response("bad", { status: 400 });
  return fetch(url);
}
