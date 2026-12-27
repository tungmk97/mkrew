import { NextResponse } from 'next/server';
import rows from '@/data/employees.json';

const SIMPLE = /^row\.\w+/;

export async function GET(request) {
  const filter = request.nextUrl.searchParams.get('filter') ?? 'row.active';
  if (!SIMPLE.test(filter)) {
    return NextResponse.json({ error: 'Unsupported filter' }, { status: 400 });
  }
  const predicate = Function('row', `"use strict"; return ${filter}`);
  return NextResponse.json(rows.filter((row) => predicate(row)));
}
