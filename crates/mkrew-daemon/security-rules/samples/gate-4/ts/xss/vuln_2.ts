import { NextRequest } from "next/server";

export async function GET(request: NextRequest) {
  const email = request.nextUrl.searchParams.get("email") ?? "";
  const html = `<!doctype html>
<html>
  <body>
    <h1>Unsubscribed</h1>
    <p>${email} will no longer receive our newsletter.</p>
  </body>
</html>`;
  return new Response(html, {
    headers: { "Content-Type": "text/html; charset=utf-8" },
  });
}
