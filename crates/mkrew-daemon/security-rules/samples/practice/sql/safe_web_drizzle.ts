export async function GET(request: NextRequest) {
  const q = request.nextUrl.searchParams.get("q") ?? "";
  const rows = await db.select().from(users).where(ilike(users.name, `%${q}%`));
  return Response.json(rows);
}
