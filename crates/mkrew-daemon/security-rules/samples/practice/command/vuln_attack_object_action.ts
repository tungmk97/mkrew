"use server";
import { execSync } from "child_process";

export async function backup({ dbName }: { dbName: string }) {
  execSync(`pg_dump ${dbName} > /backups/db.sql`);
}
