import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";

const Query = z.object({
  op: z.enum(["add", "sub", "mul"]),
  a: z.coerce.number().finite(),
  b: z.coerce.number().finite(),
});

const OPERATIONS = {
  add: (a: number, b: number) => a + b,
  sub: (a: number, b: number) => a - b,
  mul: (a: number, b: number) => a * b,
};

export async function GET(request: NextRequest) {
  const parsed = Query.safeParse(Object.fromEntries(request.nextUrl.searchParams));
  if (!parsed.success) {
    return NextResponse.json({ error: "invalid input" }, { status: 400 });
  }
  const { op, a, b } = parsed.data;
  return NextResponse.json({ value: OPERATIONS[op](a, b) });
}
