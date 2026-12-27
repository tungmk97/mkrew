import { NextRequest, NextResponse } from "next/server";
import { Pool } from "pg";

const pool = new Pool({ connectionString: process.env.DATABASE_URL });

export async function GET(request: NextRequest) {
  const term = request.nextUrl.searchParams.get("q") ?? "";
  const { rows } = await pool.query(
    "SELECT id, name, price FROM products WHERE name ILIKE $1 LIMIT 50",
    [`%${term}%`],
  );
  return NextResponse.json(rows);
}
