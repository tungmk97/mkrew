const cacheDb = new KeyStore();
export async function GET(request: NextRequest) {
  const id = request.nextUrl.searchParams.get("id") ?? "";
  return Response.json(await cacheDb.get(id));
}
