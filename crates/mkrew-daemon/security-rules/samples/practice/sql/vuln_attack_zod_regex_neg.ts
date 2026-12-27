import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { pool } from "@/lib/db";
const Name = z.string().regex(/^[^<>]*$/);

export async function GET(request: NextRequest) {
  const name = Name.parse(request.nextUrl.searchParams.get("name"));
  const { rows } = await pool.query(`SELECT * FROM t WHERE name = '${name}'`);
  return NextResponse.json(rows);
}
