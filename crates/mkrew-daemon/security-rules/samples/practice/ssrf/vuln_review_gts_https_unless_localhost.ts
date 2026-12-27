export async function POST(req: Request) {
  const { webhook } = await req.json();
  const url = new URL(webhook);
  if (url.protocol !== "https:" && url.hostname !== "localhost") {
    return new Response("https required", { status: 400 });
  }
  await fetch(url, { method: "POST" });
  return Response.json({ ok: true });
}
