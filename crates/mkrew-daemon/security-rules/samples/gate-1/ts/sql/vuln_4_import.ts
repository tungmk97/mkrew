import { NextRequest, NextResponse } from 'next/server';
import sql from 'mssql';

interface Filter {
  field: string;
  value: string;
}

function toPredicate(filters: Filter[]): string {
  return filters.map((f) => `${f.field} = '${f.value.replace(/'/g, "''")}'`).join(' AND ');
}

export async function POST(request: NextRequest) {
  const { filters } = (await request.json()) as { filters: Filter[] };
  const pool = await sql.connect(process.env.MSSQL_URL as string);
  const where = filters.length ? `WHERE ${toPredicate(filters)}` : '';

  const result = await pool.request().query(`SELECT TOP 50 id, name FROM assets ${where}`);
  return NextResponse.json(result.recordset);
}
