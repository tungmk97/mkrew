import { NextResponse } from 'next/server';
import { Parser } from 'expr-eval';

const parser = new Parser({ operators: { assignment: false } });

export async function POST(request) {
  const { expression } = await request.json();
  const isArithmetic = /^[\d\s+\-*/().]{1,200}$/.test(expression);
  if (!isArithmetic) {
    return NextResponse.json({ error: 'Numbers and operators only' }, { status: 400 });
  }
  try {
    return NextResponse.json({ result: parser.evaluate(expression) });
  } catch {
    return NextResponse.json({ error: 'Invalid expression' }, { status: 400 });
  }
}
