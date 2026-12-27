import knex from '@/lib/knex';
import { NextResponse } from 'next/server';

export async function POST(request) {
  const { category, minStock } = await request.json();
  const query = knex('inventory')
    .select('sku', 'quantity')
    .where('quantity', '>=', Number(minStock) || 0);

  if (category) {
    query.whereRaw('lower(category) = lower(?)', [String(category)]);
  }
  return NextResponse.json(await query);
}
