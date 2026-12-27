import { NextResponse } from 'next/server';

export async function GET(request) {
  const city = request.nextUrl.searchParams.get('city') ?? 'Hanoi';
  const url = new URL('https://api.weather.example.com/v1/current');
  url.searchParams.set('city', city);
  url.searchParams.set('key', process.env.WEATHER_KEY);

  const response = await fetch(url, { cache: 'no-store' });
  if (!response.ok) {
    return NextResponse.json({ error: 'upstream error' }, { status: 502 });
  }
  return NextResponse.json(await response.json());
}
