export async function POST(request: Request) {
  const { id } = await request.json();
  const rows = await db.execute(sql`SELECT * FROM t WHERE id = ${id}`);
  return Response.json(rows);
}
