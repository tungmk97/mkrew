import { NextRequest, NextResponse } from "next/server";
import { isLocalePrefixed } from "@/lib/i18n";

export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next")!;
  if (!isLocalePrefixed(next)) return NextResponse.redirect(new URL("/", request.url));
  return NextResponse.redirect(next);
}
