import { NextRequest, NextResponse } from 'next/server';
import { z } from 'zod';

const Rule = z.object({
  field: z.enum(['age', 'balance']),
  comparator: z.enum(['gt', 'lt']),
  threshold: z.number(),
});

const comparators = {
  gt: (a: number, b: number) => a > b,
  lt: (a: number, b: number) => a < b,
};

const account = { age: 31, balance: 1200 };

export async function POST(request: NextRequest) {
  const parsed = Rule.safeParse(await request.json());
  if (!parsed.success) {
    return NextResponse.json({ error: 'invalid rule' }, { status: 400 });
  }
  const { field, comparator, threshold } = parsed.data;
  return NextResponse.json({ matches: comparators[comparator](account[field], threshold) });
}
