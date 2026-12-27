import { NextResponse } from "next/server";
import axios from "axios";

export async function POST(request: Request) {
  const { imageUrl } = (await request.json()) as { imageUrl: string };
  const target = new URL(imageUrl);
  if (target.protocol !== "https:" || target.hostname !== "images.example.com") {
    return NextResponse.json({ error: "untrusted source" }, { status: 400 });
  }
  const { data } = await axios.get<ArrayBuffer>(target.href, {
    responseType: "arraybuffer",
    maxRedirects: 0,
  });
  return NextResponse.json({ bytes: data.byteLength });
}
