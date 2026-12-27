import { NextRequest, NextResponse } from "next/server";

export async function POST(request: NextRequest) {
  const { script } = await request.json();
  const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
  const fn = new AsyncFunction("ctx", script);
  return NextResponse.json(await fn({}));
}
