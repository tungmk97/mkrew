import { NextResponse } from 'next/server';

export async function POST(request) {
  const { expression } = await request.json();
  try {
    const result = eval(expression);
    return NextResponse.json({ result });
  } catch {
    return NextResponse.json({ error: 'Invalid expression' }, { status: 400 });
  }
}
