import { NextRequest, NextResponse } from "next/server";
import { getPool } from "@/lib/db";

export async function GET(request: NextRequest) {
  const q = request.nextUrl.searchParams.get("q");
  const { rows } = await getPool().query(`SELECT * FROM items WHERE name = '${q}'`);
  return NextResponse.json(rows);
}
