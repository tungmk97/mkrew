import knex from '@/lib/knex';
import { NextResponse } from 'next/server';

export async function POST(request) {
  const { category, minStock } = await request.json();
  if (Number.isNaN(Number(minStock))) {
    return NextResponse.json({ error: 'minStock must be numeric' }, { status: 400 });
  }
  const items = await knex('inventory')
    .select('sku', 'quantity')
    .where('quantity', '>=', Number(minStock))
    .whereRaw(`category = '${category}'`);
  return NextResponse.json(items);
}
