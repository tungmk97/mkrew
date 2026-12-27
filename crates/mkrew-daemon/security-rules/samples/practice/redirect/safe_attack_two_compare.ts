import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const tab = request.nextUrl.searchParams.get("tab");
  if (tab !== "/home" && tab !== "/billing") return new Response("bad", { status: 400 });
  return NextResponse.redirect(tab);
}
