export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const target = searchParams.get("url")!;
  const r = await fetch(target);
  return new Response(await r.text());
}
