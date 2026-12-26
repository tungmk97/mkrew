export async function GET(request: NextRequest) {
  const q = request.nextUrl.searchParams.get("q");
  const rows = await pool.query("SELECT * FROM t WHERE n = $1", [q]);
  return Response.json(rows.rows);
}
