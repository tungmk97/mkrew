"use server";

import { sql } from "drizzle-orm";
import { z } from "zod";
import { db } from "@/lib/db";

const Filter = z.object({
  region: z.string().min(2),
  since: z.string().min(1),
});

export async function loadSales(input: z.infer<typeof Filter>) {
  const filter = Filter.parse(input);
  const statement = "SELECT day, total FROM sales WHERE region = '" + filter.region + "' AND day >= '" + filter.since + "'";
  const result = await db.execute(sql.raw(statement));
  return result.rows;
}
