import { NextResponse } from "next/server";

const WEATHER_API = "https://api.weather.example.com/v2/forecast";

export async function GET(request: Request) {
  const city = new URL(request.url).searchParams.get("city") ?? "Hanoi";
  const url = new URL(WEATHER_API);
  url.searchParams.set("city", city);
  url.searchParams.set("key", process.env.WEATHER_KEY!);

  const response = await fetch(url, { next: { revalidate: 600 } });
  if (!response.ok) {
    return NextResponse.json({ error: "upstream failed" }, { status: 502 });
  }
  return NextResponse.json(await response.json());
}
