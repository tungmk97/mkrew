import { NextRequest, NextResponse } from "next/server";

const ALLOWED_HOSTS = new Set(["shop.example.com", "help.example.com"]);

export function GET(request: NextRequest) {
  const raw = request.nextUrl.searchParams.get("target") ?? "";
  const target = URL.canParse(raw) ? new URL(raw) : null;
  if (!target || target.protocol !== "https:" || !ALLOWED_HOSTS.has(target.hostname)) {
    return NextResponse.json({ error: "invalid target" }, { status: 400 });
  }
  return NextResponse.redirect(target);
}
