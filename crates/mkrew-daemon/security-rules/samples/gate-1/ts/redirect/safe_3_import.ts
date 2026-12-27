import { NextRequest, NextResponse } from 'next/server';

const SECTIONS = ['overview', 'reports', 'settings'] as const;

export function GET(request: NextRequest) {
  const wanted = request.nextUrl.searchParams.get('section');
  const section = SECTIONS.find((name) => name === wanted) ?? 'overview';

  return NextResponse.redirect(new URL(`/dashboard/${section}`, request.url));
}
