import { NextResponse } from 'next/server';
import { createSession } from '@/lib/session';

export async function GET(request) {
  const { searchParams } = new URL(request.url);
  const next = searchParams.get('next') ?? '/dashboard';

  await createSession(searchParams.get('token'));

  return NextResponse.redirect(new URL(next, request.url));
}
