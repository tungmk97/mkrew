import { NextRequest, NextResponse } from "next/server";

const INTERNAL = new Set(["app.example.com", "docs.example.com"]);

export function GET(request: NextRequest) {
  const destination = request.nextUrl.searchParams.get("to") ?? "https://app.example.com";
  const parsed = new URL(destination, request.url);
  if (!INTERNAL.has(parsed.hostname)) {
    console.warn(`redirect leaving the site: ${parsed.hostname}`);
  }
  return NextResponse.redirect(parsed);
}
