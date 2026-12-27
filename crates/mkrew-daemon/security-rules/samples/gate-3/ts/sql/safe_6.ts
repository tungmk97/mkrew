"use server";

import { Pool } from "pg";
import { z } from "zod";

const pool = new Pool();

const Filter = z.object({
  regions: z.array(z.string()).min(1).max(20),
  since: z.coerce.date(),
});

export async function loadSales(input: unknown) {
  const { regions, since } = Filter.parse(input);
  const placeholders = regions.map((_, i) => `$${i + 2}`).join(", ");
  const statement = `SELECT day, total FROM sales WHERE day >= $1 AND region IN (${placeholders})`;
  const { rows } = await pool.query(statement, [since, ...regions]);
  return rows;
}
