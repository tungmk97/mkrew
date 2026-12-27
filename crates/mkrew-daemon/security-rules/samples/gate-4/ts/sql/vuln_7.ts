"use server";

import { sql } from "drizzle-orm";
import { db } from "@/db";

export async function archiveNotes(ids: string[], ownerId: number) {
  if (!Array.isArray(ids) || ids.length === 0 || ids.length > 100) {
    throw new Error("Select between 1 and 100 notes");
  }
  const list = ids.map((id) => `'${id}'`).join(",");
  await db.execute(
    sql`UPDATE notes SET archived = true WHERE owner_id = ${Number(ownerId)} AND id IN (${sql.raw(list)})`,
  );
}
