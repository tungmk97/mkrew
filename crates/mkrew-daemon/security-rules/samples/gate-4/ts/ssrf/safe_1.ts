import { NextRequest, NextResponse } from "next/server";

export async function GET(request: NextRequest) {
  const city = request.nextUrl.searchParams.get("city") ?? "Hanoi";
  const url = new URL("https://api.weather.example.com/v1/current");
  url.searchParams.set("q", city);
  url.searchParams.set("key", process.env.WEATHER_KEY ?? "");

  const upstream = await fetch(url, { next: { revalidate: 600 } });
  if (!upstream.ok) {
    return NextResponse.json({ error: "weather unavailable" }, { status: 502 });
  }
  return NextResponse.json(await upstream.json());
}
