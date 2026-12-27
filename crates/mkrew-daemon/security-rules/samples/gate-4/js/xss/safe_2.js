import escapeHtml from 'escape-html';

export async function GET(request) {
  const { searchParams } = new URL(request.url);
  const name = searchParams.get('name') ?? 'friend';

  const html = `<!doctype html>
<html>
  <body><h1>Welcome, ${escapeHtml(name)}!</h1></body>
</html>`;

  return new Response(html, {
    headers: { 'Content-Type': 'text/html; charset=utf-8' },
  });
}
