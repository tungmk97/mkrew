import { NextResponse } from 'next/server';

export async function GET(request) {
  const city = request.nextUrl.searchParams.get('city') ?? '';
  const url = new URL('https://api.openweathermap.org/data/2.5/weather');
  url.searchParams.set('q', city);
  url.searchParams.set('appid', process.env.WEATHER_KEY);

  const response = await fetch(url);
  if (!response.ok) {
    return NextResponse.json({ error: 'Lookup failed' }, { status: 502 });
  }
  return NextResponse.json(await response.json());
}
