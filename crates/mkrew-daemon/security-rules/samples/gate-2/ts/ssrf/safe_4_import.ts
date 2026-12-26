import { NextRequest, NextResponse } from 'next/server';

const API = process.env.SEARCH_API ?? 'https://search.example.com';

export async function GET(request: NextRequest) {
  const term = request.nextUrl.searchParams.get('q') ?? '';
  const page = Number(request.nextUrl.searchParams.get('page')) || 1;

  const endpoint = new URL('/v2/query', API);
  endpoint.searchParams.set('q', term);
  endpoint.searchParams.set('page', String(page));

  const response = await fetch(endpoint, { next: { revalidate: 60 } });
  if (!response.ok) {
    return NextResponse.json({ results: [] }, { status: 502 });
  }
  return NextResponse.json(await response.json());
}
