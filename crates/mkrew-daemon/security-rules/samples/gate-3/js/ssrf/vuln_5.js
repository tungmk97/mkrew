import { data } from 'react-router';

const CDN = 'https://cdn.acme.com';

export async function loader({ request }) {
  const src = new URL(request.url).searchParams.get('src') ?? '';
  if (!src.startsWith(CDN)) {
    throw data('Unsupported source', { status: 400 });
  }
  const upstream = await fetch(src);
  const bytes = Buffer.from(await upstream.arrayBuffer());
  return data({
    length: bytes.length,
    preview: bytes.toString('base64'),
  });
}
