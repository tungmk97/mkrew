import { NextResponse } from 'next/server';

const BLOCKED_HOSTS = ['localhost', '127.0.0.1', '0.0.0.0'];

export async function POST(request) {
  const { imageUrl } = await request.json();
  const { hostname } = new URL(imageUrl);
  if (BLOCKED_HOSTS.includes(hostname)) {
    return NextResponse.json({ error: 'Blocked host' }, { status: 400 });
  }
  const upstream = await fetch(imageUrl);
  return new NextResponse(await upstream.arrayBuffer(), {
    headers: { 'Content-Type': 'image/png', 'X-Content-Type-Options': 'nosniff' },
  });
}
