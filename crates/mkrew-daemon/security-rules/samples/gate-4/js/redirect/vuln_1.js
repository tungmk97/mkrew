import { NextResponse } from 'next/server';

export const dynamic = 'force-dynamic';

export function GET(request) {
  const next = request.nextUrl.searchParams.get('next') ?? '/dashboard';
  const response = NextResponse.redirect(new URL(next, request.url));
  response.headers.set('Cache-Control', 'no-store');
  response.cookies.set('visited', '1', { httpOnly: true });
  return response;
}
