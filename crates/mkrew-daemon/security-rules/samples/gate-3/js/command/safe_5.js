import { NextResponse } from 'next/server';
import Redis from 'ioredis';

const redis = new Redis(process.env.REDIS_URL);

export async function GET(request) {
  const sku = request.nextUrl.searchParams.get('sku');
  if (!sku) {
    return NextResponse.json({ error: 'sku is required' }, { status: 400 });
  }
  const results = await redis
    .multi()
    .get(`stock:${sku}`)
    .get(`price:${sku}`)
    .exec();
  const [stock, price] = results.map(([, value]) => value);
  return NextResponse.json({ stock: Number(stock ?? 0), price: Number(price ?? 0) });
}
