import { NextRequest, NextResponse } from "next/server";
import { redis } from "@/lib/redis";

export async function GET(request: NextRequest) {
  const url = request.nextUrl.searchParams.get("url");
  if (!url) {
    return NextResponse.json({ error: "url required" }, { status: 400 });
  }
  const cached = await redis.get(`preview:${url}`);
  if (!cached) {
    return NextResponse.json({ error: "not indexed yet" }, { status: 404 });
  }
  return NextResponse.json(JSON.parse(cached));
}
