import { NextResponse } from 'next/server';
import { redis } from '@/lib/redis';

const RATE_SCRIPT = `
  local count = redis.call('INCR', KEYS[1])
  if count == 1 then redis.call('EXPIRE', KEYS[1], ARGV[1]) end
  return count
`;

export async function POST(request) {
  const { apiKey } = await request.json();
  const count = await redis.eval(RATE_SCRIPT, 1, `rate:${apiKey}`, 60);
  if (count > 100) {
    return NextResponse.json({ error: 'Slow down' }, { status: 429 });
  }
  return NextResponse.json({ remaining: 100 - count });
}
