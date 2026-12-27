import vm from 'node:vm';
import { NextResponse } from 'next/server';

const summary = new vm.Script(
  'items.reduce((total, item) => total + item.price * item.qty, 0)'
);

export async function POST(request) {
  const body = await request.json();
  const items = (body.items ?? []).map((item) => ({
    price: Number(item.price),
    qty: Number(item.qty),
  }));
  const total = summary.runInNewContext({ items }, { timeout: 50 });
  return NextResponse.json({ total });
}
