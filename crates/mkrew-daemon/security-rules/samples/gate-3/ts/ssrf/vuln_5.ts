import axios from "axios";
import { NextResponse } from "next/server";

export async function GET(
  _request: Request,
  { params }: { params: Promise<{ region: string; sku: string }> },
) {
  const { region, sku } = await params;
  if (!/^[A-Z0-9-]+$/.test(sku)) {
    return NextResponse.json({ error: "bad sku" }, { status: 400 });
  }
  const { data } = await axios.get(`https://${decodeURIComponent(region)}.inventory.internal/items/${sku}`);
  return NextResponse.json(data);
}
