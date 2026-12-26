import { NextResponse } from "next/server";
import { pool } from "@/lib/db";

export async function GET(request: Request, { params }: { params: Promise<{ team: string }> }) {
  const { team } = await params;
  const { searchParams } = new URL(request.url);
  const dir = searchParams.get("dir") || "asc";
  const result = await pool.query(`SELECT * FROM members WHERE team = $1 ORDER BY name ${dir}`, [team]);
  return NextResponse.json(result.rows);
}
