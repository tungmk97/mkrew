import { NextResponse } from 'next/server';
import { pool } from '@/lib/db';

export async function GET(request) {
  const term = request.nextUrl.searchParams.get('q') ?? '';
  const { rows } = await pool.query(
    `SELECT id, name, price FROM products WHERE name ILIKE '%${term}%' LIMIT 50`,
  );
  return NextResponse.json(rows);
}
