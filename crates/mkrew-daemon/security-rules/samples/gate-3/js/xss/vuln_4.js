export async function GET(request) {
  const { searchParams } = new URL(request.url);
  const name = searchParams.get('name') ?? 'subscriber';

  const html = `<!doctype html>
<html>
  <body>
    <h1>Goodbye, ${name}</h1>
    <p>You have been removed from the list.</p>
  </body>
</html>`;

  return new Response(html, {
    headers: { 'Content-Type': 'text/html; charset=utf-8' },
  });
}
