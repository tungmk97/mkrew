export async function POST(request: Request) {
  const { sort } = await request.json();
  const rows = await db.execute(sql.raw(`SELECT * FROM t ORDER BY ${sort}`));
  return Response.json(rows);
}
