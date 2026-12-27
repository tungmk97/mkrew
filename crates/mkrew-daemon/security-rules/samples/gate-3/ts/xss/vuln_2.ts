import { NextRequest } from "next/server";

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("name") ?? "friend";
  const cleaned = name.replace(/<script/g, "");
  const html = `<!doctype html>
<html>
  <body>
    <h1>Unsubscribed</h1>
    <p>Goodbye, ${cleaned}.</p>
  </body>
</html>`;
  return new Response(html, {
    headers: { "Content-Type": "text/html; charset=utf-8" },
  });
}
