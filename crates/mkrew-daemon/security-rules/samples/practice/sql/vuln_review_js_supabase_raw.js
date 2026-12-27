import { sql } from "@vercel/postgres";

export async function GET(request) {
  const id = new URL(request.url).searchParams.get("id");
  const { rows } = await sql.query(`SELECT * FROM invoices WHERE id = ${id}`);
  return Response.json(rows);
}
