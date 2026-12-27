import { NextResponse } from 'next/server';

export function GET(request) {
  const next = request.nextUrl.searchParams.get('next') ?? '/dashboard';
  const { origin } = request.nextUrl;
  const target = new URL(next, origin);
  const destination = target.origin === origin ? target : new URL('/dashboard', origin);

  return NextResponse.redirect(destination);
}
