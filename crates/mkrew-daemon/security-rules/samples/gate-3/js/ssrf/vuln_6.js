const DENIED_HOSTS = new Set(['localhost', '127.0.0.1', '169.254.169.254']);

export async function POST(request) {
  const { imageUrl } = await request.json();
  const parsed = new URL(imageUrl);

  if (DENIED_HOSTS.has(parsed.hostname)) {
    return Response.json({ error: 'Host not permitted' }, { status: 400 });
  }

  const image = await fetch(parsed);
  const size = (await image.arrayBuffer()).byteLength;
  return Response.json({ type: image.headers.get('content-type'), size });
}
