export async function GET(request: NextRequest) {
  const next = request.nextUrl.searchParams.get("next") ?? "/";
  if (!next.startsWith("/") || next.startsWith("//")) return new Response(null, { status: 400 });
  return NextResponse.redirect(new URL(next, request.url));
}
