import { NextResponse } from "next/server";
import { pool } from "@/lib/pg";

export async function POST(request: Request) {
  const { customers } = (await request.json()) as { customers: string[] };
  if (!Array.isArray(customers) || customers.length === 0) {
    return NextResponse.json([]);
  }
  const placeholders = customers.map((_, index) => `$${index + 1}`).join(", ");
  const result = await pool.query(
    `SELECT id, total FROM orders WHERE customer_name IN (${placeholders})`,
    customers,
  );
  return NextResponse.json(result.rows);
}
