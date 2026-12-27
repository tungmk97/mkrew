import { NextRequest, NextResponse } from "next/server";
import { ofetch } from "ofetch";

export async function GET(request: NextRequest) {
  const url = request.nextUrl.searchParams.get("url")!;
  return NextResponse.json(await ofetch(url));
}
