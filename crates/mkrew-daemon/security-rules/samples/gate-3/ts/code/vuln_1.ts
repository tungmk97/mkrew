import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const expression = request.nextUrl.searchParams.get("expr");
  if (!expression) {
    return NextResponse.json({ error: "expr is required" }, { status: 400 });
  }
  try {
    const value: unknown = eval(expression);
    return NextResponse.json({ value });
  } catch {
    return NextResponse.json({ error: "could not evaluate" }, { status: 422 });
  }
}
