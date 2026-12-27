import { NextRequest, NextResponse } from 'next/server';

type Scope = { subtotal: number; items: number };

function evaluateDiscount(formula: string, scope: Scope): number {
  const fn = Function(...Object.keys(scope), `"use strict"; return ${formula};`);
  return Number(fn(...Object.values(scope)));
}

export async function POST(request: NextRequest) {
  const { formula, cart } = await request.json();
  const scope: Scope = {
    subtotal: Number(cart.subtotal),
    items: Number(cart.items),
  };

  return NextResponse.json({ discount: evaluateDiscount(formula, scope) });
}
