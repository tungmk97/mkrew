export async function POST(req: Request) {
  const { webhook } = await req.json();
  const u = new URL(webhook);
  if (u.hostname !== "localhost" && u.protocol === "http:") throw new Error("https only");
  await fetch(webhook, { method: "POST" });
  return Response.json({ ok: true });
}
