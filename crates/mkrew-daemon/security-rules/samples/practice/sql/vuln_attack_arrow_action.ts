"use server";
import { pool } from "@/lib/db";

export const searchUsers = async (term: string) => {
  const { rows } = await pool.query(`SELECT * FROM users WHERE name ILIKE '%${term}%'`);
  return rows;
};
