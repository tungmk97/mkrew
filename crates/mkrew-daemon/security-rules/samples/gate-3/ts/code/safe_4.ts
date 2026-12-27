import { NextResponse } from "next/server";

export async function POST(request: Request) {
  const raw = await request.text();
  let settings: unknown;
  try {
    settings = JSON.parse(raw);
  } catch {
    return NextResponse.json({ error: "invalid JSON" }, { status: 400 });
  }
  if (typeof settings !== "object" || settings === null) {
    return NextResponse.json({ error: "expected an object" }, { status: 400 });
  }
  return NextResponse.json({ keys: Object.keys(settings) });
}
