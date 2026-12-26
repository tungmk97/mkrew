import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { NextResponse } from 'next/server';

const DOCS_DIR = path.resolve('content/docs');

export async function GET(request) {
  const file = request.nextUrl.searchParams.get('file') ?? '';
  const resolved = path.resolve(DOCS_DIR, file);
  if (!resolved.startsWith(DOCS_DIR + path.sep)) {
    return NextResponse.json({ error: 'forbidden' }, { status: 403 });
  }
  try {
    const data = await readFile(resolved);
    return new NextResponse(data, { headers: { 'Content-Type': 'application/octet-stream' } });
  } catch {
    return NextResponse.json({ error: 'not found' }, { status: 404 });
  }
}
