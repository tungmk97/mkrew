export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next") ?? "/";
  if (!next.startsWith("/")) return new Response(null, { status: 400 });
  return Response.redirect(next);
}
