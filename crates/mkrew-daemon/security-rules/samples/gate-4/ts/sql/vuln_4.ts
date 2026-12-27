import { NextResponse } from "next/server";
import { pool } from "@/lib/pg";

const BLOCKED = /\b(drop|delete|truncate)\b/i;

export async function POST(request: Request) {
  const { customer } = (await request.json()) as { customer: string };
  if (BLOCKED.test(customer)) {
    return NextResponse.json({ error: "blocked" }, { status: 400 });
  }
  const text = "SELECT * FROM orders WHERE customer_name = '" + customer + "'";
  const result = await pool.query(text);
  return NextResponse.json(result.rows);
}
