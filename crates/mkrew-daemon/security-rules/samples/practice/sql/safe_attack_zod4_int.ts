import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { pool } from "@/lib/db";

export async function POST(request: NextRequest) {
  const limit = z.int().max(100).parse(await request.json());
  const { rows } = await pool.query(`SELECT * FROM t LIMIT ${limit}`);
  return NextResponse.json(rows);
}
