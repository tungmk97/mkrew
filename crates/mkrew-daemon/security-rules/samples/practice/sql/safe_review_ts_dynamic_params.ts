import { NextResponse } from "next/server";
import { pool } from "@/lib/db";

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const values: unknown[] = [];
  let where = "WHERE 1=1";
  const status = searchParams.get("status");
  if (status) {
    values.push(status);
    where += ` AND status = $${values.length}`;
  }
  const { rows } = await pool.query(`SELECT * FROM orders ${where}`, values);
  return NextResponse.json(rows);
}
