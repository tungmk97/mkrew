export async function GET(request: NextRequest) {
  const u = new URL(request.nextUrl.searchParams.get("u") ?? "");
  if (!ALLOWED.has(u.hostname)) return new Response(null, { status: 400 });
  return fetch(u);
}
