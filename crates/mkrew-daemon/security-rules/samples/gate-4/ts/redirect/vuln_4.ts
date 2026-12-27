import { NextRequest, NextResponse } from "next/server";

const SITE = "shop.example.com";

export function GET(request: NextRequest) {
  const target = request.nextUrl.searchParams.get("target") ?? `https://${SITE}`;
  if (!/^https?:\/\//.test(target) || !target.includes(SITE)) {
    return NextResponse.json({ error: "invalid target" }, { status: 400 });
  }
  return NextResponse.redirect(target);
}
