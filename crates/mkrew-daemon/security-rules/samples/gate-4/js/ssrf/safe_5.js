import { NextResponse } from 'next/server';
import { redis } from '@/lib/redis';

export async function POST(request) {
  const { url } = await request.json();
  const cached = await redis.get(`preview:${url}`);
  if (!cached) {
    await redis.lpush('preview:pending', JSON.stringify({ requestedAt: Date.now() }));
    return NextResponse.json({ status: 'pending' }, { status: 202 });
  }
  return NextResponse.json(JSON.parse(cached));
}
