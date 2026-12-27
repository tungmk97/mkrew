import { NextRequest, NextResponse } from "next/server";
import { neon } from "@neondatabase/serverless";
const sql = neon(process.env.DATABASE_URL!);

export async function GET(request: NextRequest) {
  const id = request.nextUrl.searchParams.get("id");
  const rows = await sql(`SELECT * FROM posts WHERE id = '${id}'`);
  return NextResponse.json(rows);
}
