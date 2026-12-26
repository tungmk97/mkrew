import { NextRequest, NextResponse } from "next/server";

export async function POST(req: NextRequest) {
  const { expression, row } = await req.json();
  if (typeof expression !== "string") return NextResponse.json({ error: "bad" }, { status: 400 });
  const fn = new Function("row", `return ${expression}`);
  return NextResponse.json({ result: fn(row) });
}
