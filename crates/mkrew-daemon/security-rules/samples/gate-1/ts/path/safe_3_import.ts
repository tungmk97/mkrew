import { NextRequest, NextResponse } from 'next/server';
import { readFile } from 'node:fs/promises';
import path from 'node:path';

const CONTENT_ROOT = path.resolve(process.cwd(), 'content');

function withinRoot(candidate: string): boolean {
  const relative = path.relative(CONTENT_ROOT, candidate);
  return relative !== '' && !relative.startsWith('..') && !path.isAbsolute(relative);
}

export async function GET(request: NextRequest) {
  const slug = request.nextUrl.searchParams.get('slug') ?? 'index';
  const file = path.resolve(CONTENT_ROOT, `${slug}.mdx`);
  if (!withinRoot(file)) {
    return NextResponse.json({ error: 'not found' }, { status: 404 });
  }
  return NextResponse.json({ body: await readFile(file, 'utf8') });
}
