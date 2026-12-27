import { NextResponse } from 'next/server';

export function middleware(request) {
  const { pathname, searchParams } = request.nextUrl;
  const continueTo = searchParams.get('continue');
  const session = request.cookies.get('session');

  if (pathname === '/signin' && session && continueTo) {
    return NextResponse.redirect(new URL(continueTo, request.url));
  }
  return NextResponse.next();
}

export const config = { matcher: ['/signin'] };
