import { readFile } from 'node:fs/promises';
import path from 'node:path';

const EXPORT_DIR = path.join(process.cwd(), 'exports');

export async function GET(request) {
  const file = request.nextUrl.searchParams.get('file');
  if (!file) {
    return new Response('Missing file', { status: 400 });
  }
  const body = await readFile(path.join(EXPORT_DIR, file));
  return new Response(body, {
    headers: {
      'Content-Type': 'application/octet-stream',
      'Content-Disposition': 'attachment',
    },
  });
}
