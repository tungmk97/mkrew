import { createReadStream } from 'node:fs';
import { Readable } from 'node:stream';
import path from 'node:path';

const LOG_DIR = '/var/log/myapp';

export async function POST(request) {
  const { segment } = await request.json();

  if (segment.includes('..') || segment.startsWith('/')) {
    return Response.json({ error: 'Invalid segment' }, { status: 400 });
  }

  const decoded = decodeURIComponent(segment);
  const stream = createReadStream(path.join(LOG_DIR, decoded));
  return new Response(Readable.toWeb(stream), {
    headers: { 'Content-Type': 'text/plain; charset=utf-8' },
  });
}
