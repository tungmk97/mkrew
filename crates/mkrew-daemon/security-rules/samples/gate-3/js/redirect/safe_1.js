import { NextResponse } from 'next/server';
import { createSession } from '@/lib/session';

export async function GET(request) {
  const { origin, searchParams } = new URL(request.url);
  let target = new URL('/dashboard', origin);

  const next = searchParams.get('next');
  if (next) {
    const candidate = new URL(next, origin);
    if (candidate.origin === origin) target = candidate;
  }

  await createSession(searchParams.get('token'));
  return NextResponse.redirect(target);
}
