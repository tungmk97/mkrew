import { NextRequest } from "next/server";
import escapeHtml from "escape-html";

export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("name") ?? "friend";
  const html = `<!doctype html>
<html>
  <body>
    <h1>Unsubscribed</h1>
    <p>Goodbye, ${escapeHtml(name)}.</p>
  </body>
</html>`;
  return new Response(html, {
    headers: { "Content-Type": "text/html; charset=utf-8" },
  });
}
