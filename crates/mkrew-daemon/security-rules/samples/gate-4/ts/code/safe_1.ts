import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";

const OPERATORS = {
  add: (a: number, b: number) => a + b,
  sub: (a: number, b: number) => a - b,
  mul: (a: number, b: number) => a * b,
  div: (a: number, b: number) => a / b,
};

const query = z.object({
  op: z.enum(["add", "sub", "mul", "div"]),
  a: z.coerce.number(),
  b: z.coerce.number(),
});

export async function GET(request: NextRequest) {
  const parsed = query.safeParse(Object.fromEntries(request.nextUrl.searchParams));
  if (!parsed.success) {
    return NextResponse.json({ error: "bad input" }, { status: 400 });
  }
  const { op, a, b } = parsed.data;
  return NextResponse.json({ value: OPERATORS[op](a, b) });
}
