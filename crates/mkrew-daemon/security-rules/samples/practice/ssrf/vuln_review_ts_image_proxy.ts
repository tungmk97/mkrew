import { NextRequest } from "next/server";

export async function GET(req: NextRequest) {
  const src = req.nextUrl.searchParams.get("src");
  if (!src || !/\.(png|jpe?g|webp)$/i.test(src)) return new Response("bad image", { status: 400 });
  const upstream = await fetch(src);
  return new Response(upstream.body, { headers: { "content-type": "image/png" } });
}
