import { NextResponse } from "next/server";
import axios from "axios";

const TRUSTED = "https://images.example.com";

export async function POST(request: Request) {
  const { imageUrl } = (await request.json()) as { imageUrl: string };
  if (!imageUrl.startsWith(TRUSTED)) {
    return NextResponse.json({ error: "untrusted source" }, { status: 400 });
  }
  const { data } = await axios.get<ArrayBuffer>(imageUrl, { responseType: "arraybuffer" });
  return NextResponse.json({ bytes: data.byteLength });
}
