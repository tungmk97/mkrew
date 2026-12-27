import { pool } from "./db";
export async function PUT(request: Request) {
  const { column } = (await request.json()) as { column: string };
  const { rows } = await pool.query(`SELECT ${column} FROM reports`);
  return Response.json(rows);
}
