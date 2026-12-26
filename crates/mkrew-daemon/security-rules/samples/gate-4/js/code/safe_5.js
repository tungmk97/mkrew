import { NextResponse } from 'next/server';
import rows from '@/data/employees.json';

const FIELDS = new Set(['department', 'title', 'office']);

export async function GET(request) {
  const { searchParams } = request.nextUrl;
  const field = searchParams.get('field');
  const value = searchParams.get('value');
  if (!FIELDS.has(field)) {
    return NextResponse.json({ error: 'Unsupported filter' }, { status: 400 });
  }
  return NextResponse.json(rows.filter((row) => row[field] === value));
}
