import { pool } from "@/lib/db";
export async function GET(req: Request) {
  const name = new URL(req.url).searchParams.get("name") ?? "";
  if (!/^[\w\s'=-]+$/.test(name)) return new Response("bad", { status: 400 });
  return Response.json((await pool.query(`SELECT * FROM people WHERE name = '${name}'`)).rows);
}
