export async function GET(request: any) {
  const target = request.nextUrl.searchParams.get("target");
  const answer = await fetch(new URL(target));
  return new Response(await answer.text());
}
