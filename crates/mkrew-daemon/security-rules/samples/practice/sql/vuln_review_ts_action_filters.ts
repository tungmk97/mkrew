"use server";
import { db } from "@/lib/db";
import { sql } from "drizzle-orm";

export async function searchOrders(filters: { status?: string; from?: string }) {
  const where: string[] = [];
  if (filters.status) where.push(`status = '${filters.status}'`);
  if (filters.from) where.push(`created_at > '${filters.from}'`);
  return db.execute(sql.raw(`SELECT * FROM orders ${where.length ? "WHERE " + where.join(" AND ") : ""}`));
}
