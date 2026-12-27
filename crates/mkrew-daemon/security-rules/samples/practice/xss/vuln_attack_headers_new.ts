import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("name");
  const headers = new Headers();
  headers.set("content-type", "text/html; charset=utf-8");
  return new Response(`<h1>${name}</h1>`, { headers });
}
