export async function GET(request: NextRequest) {
  const u = request.nextUrl.searchParams.get("u") ?? "";
  if (!u.startsWith("https://")) return new Response("bad", { status: 400 });
  return fetch(u);
}
