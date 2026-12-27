export async function GET(request: Request) {
  const { searchParams, origin } = new URL(request.url);
  const code = searchParams.get("code") ?? "";
  return NextResponse.redirect(`${origin}/done?code=${encodeURIComponent(code)}`);
}
