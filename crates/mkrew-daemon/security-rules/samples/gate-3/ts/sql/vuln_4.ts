import mysql from "mysql2/promise";

const pool = mysql.createPool(process.env.DATABASE_URL!);

function escapeQuotes(value: string): string {
  return value.replace("'", "''");
}

export async function POST(request: Request) {
  const { email } = (await request.json()) as { email: string };
  const [rows] = await pool.query(
    `SELECT id, plan FROM subscribers WHERE email = '${escapeQuotes(email)}'`,
  );
  return Response.json(rows);
}
