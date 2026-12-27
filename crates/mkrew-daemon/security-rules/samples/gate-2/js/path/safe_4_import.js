import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { NextResponse } from 'next/server';

const POSTS = path.join(process.cwd(), 'content', 'posts');
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;

export async function GET(_request, { params }) {
  const { slug } = await params;
  if (!SLUG.test(slug)) {
    return NextResponse.json({ error: 'not found' }, { status: 404 });
  }
  try {
    const markdown = await readFile(path.join(POSTS, `${slug}.md`), 'utf8');
    return NextResponse.json({ markdown });
  } catch {
    return NextResponse.json({ error: 'not found' }, { status: 404 });
  }
}
