const ENTITIES = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };

function escapeHtml(value) {
  return value.replace(/[&<>"']/g, (char) => ENTITIES[char]);
}

export async function GET(request) {
  const { searchParams } = new URL(request.url);
  const name = escapeHtml(searchParams.get('name') ?? 'subscriber');

  return new Response(`<!doctype html><h1>Goodbye, ${name}</h1>`, {
    headers: { 'Content-Type': 'text/html; charset=utf-8' },
  });
}
