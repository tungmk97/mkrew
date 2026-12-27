import { pool } from "@/lib/db";
const cache = new Map<string, unknown>();
export async function GET(req: Request) {
  const sort = new URL(req.url).searchParams.get("sort") ?? "";
  if (!cache.has(sort)) {
    const { rows } = await pool.query(`SELECT * FROM t ORDER BY ${sort}`);
    cache.set(sort, rows);
    return Response.json(rows);
  }
  return Response.json(cache.get(sort));
}
