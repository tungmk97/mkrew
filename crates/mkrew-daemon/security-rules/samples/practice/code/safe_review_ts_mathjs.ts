import { evaluate } from "mathjs";
import { NextRequest, NextResponse } from "next/server";

export async function POST(req: NextRequest) {
  const { expression } = await req.json();
  return NextResponse.json({ result: evaluate(expression) });
}
