import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { NextResponse } from 'next/server';

const DOCS_DIR = path.join(process.cwd(), 'content', 'docs');

export async function GET(request) {
  const file = request.nextUrl.searchParams.get('file');
  try {
    const data = await readFile(path.join(DOCS_DIR, file));
    return new NextResponse(data, {
      headers: { 'Content-Type': 'application/octet-stream' },
    });
  } catch {
    return NextResponse.json({ error: 'not found' }, { status: 404 });
  }
}
