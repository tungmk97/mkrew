import { readFile } from "node:fs/promises";
import { NextRequest, NextResponse } from "next/server";
export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("name");
  const text = await readFile(`./content/${name}`, "utf8");
  return NextResponse.json({ text });
}
