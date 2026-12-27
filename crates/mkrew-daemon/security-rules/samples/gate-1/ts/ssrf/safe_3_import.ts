import { NextRequest, NextResponse } from 'next/server';

const ALLOWED_HOSTS = new Set(['images.unsplash.com', 'cdn.shopify.com']);

export async function GET(request: NextRequest) {
  let target: URL;
  try {
    target = new URL(request.nextUrl.searchParams.get('src') ?? '');
  } catch {
    return NextResponse.json({ error: 'bad address' }, { status: 400 });
  }
  if (target.protocol !== 'https:' || !ALLOWED_HOSTS.has(target.hostname)) {
    return NextResponse.json({ error: 'host not allowed' }, { status: 403 });
  }

  const image = await fetch(target, { redirect: 'error' });
  return NextResponse.json({
    size: Number(image.headers.get('content-length')),
    mime: image.headers.get('content-type'),
  });
}
