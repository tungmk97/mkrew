import { readFile } from 'node:fs/promises';
import path from 'node:path';

const EXPORT_DIR = path.resolve('exports');

export async function GET(request) {
  const file = request.nextUrl.searchParams.get('file') ?? '';
  const target = path.resolve(EXPORT_DIR, file);
  if (!target.startsWith(EXPORT_DIR + path.sep)) {
    return new Response('Invalid file', { status: 400 });
  }
  const body = await readFile(target);
  return new Response(body, {
    headers: {
      'Content-Type': 'application/octet-stream',
      'Content-Disposition': 'attachment',
    },
  });
}
