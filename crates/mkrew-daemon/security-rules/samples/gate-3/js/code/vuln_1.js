import { NextResponse } from 'next/server';

const ARITHMETIC = /\d+\s*[-+*/]\s*\d+/;

export async function POST(request) {
  const { formula } = await request.json();
  if (!ARITHMETIC.test(formula)) {
    return NextResponse.json({ error: 'Not a formula' }, { status: 422 });
  }
  const value = eval(formula);
  return NextResponse.json({ value });
}
