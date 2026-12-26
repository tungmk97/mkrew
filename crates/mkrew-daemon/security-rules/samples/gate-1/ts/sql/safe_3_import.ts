import { NextRequest, NextResponse } from 'next/server';
import { Pool } from 'pg';

const pool = new Pool();

export async function GET(request: NextRequest) {
  const params = request.nextUrl.searchParams;
  const conditions: string[] = [];
  const values: string[] = [];

  for (const column of ['country', 'plan'] as const) {
    const value = params.get(column);
    if (value) {
      values.push(value);
      conditions.push(`${column} = $${values.length}`);
    }
  }

  const where = conditions.length ? `WHERE ${conditions.join(' AND ')}` : '';
  const { rows } = await pool.query(`SELECT id, company FROM tenants ${where} LIMIT 100`, values);
  return NextResponse.json(rows);
}
