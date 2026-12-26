import { NextRequest, NextResponse } from 'next/server';

const LINKED_ORIGINS = ['https://shop.example.com', 'https://help.example.com'];

export async function GET(request: NextRequest) {
  const raw = request.nextUrl.searchParams.get('url');
  const home = new URL('/', request.url);
  if (!raw || !URL.canParse(raw)) {
    return NextResponse.redirect(home);
  }
  const target = new URL(raw);
  return NextResponse.redirect(LINKED_ORIGINS.includes(target.origin) ? target : home);
}
