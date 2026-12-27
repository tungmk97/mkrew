import { NextResponse } from 'next/server';

export async function GET(request) {
  const url = request.nextUrl.searchParams.get('url');
  if (!url) {
    return NextResponse.json({ error: 'url is required' }, { status: 400 });
  }
  const response = await fetch(url, { cache: 'no-store' });
  const body = await response.text();
  return NextResponse.json({ status: response.status, body });
}
