import { NextRequest, NextResponse } from "next/server";
import { Pool } from "pg";

const pool = new Pool();

const commandPattern = /^(\w+)\s+(.*)$/;

export async function POST(request: NextRequest) {
  const { message } = (await request.json()) as { message: string };
  const match = commandPattern.exec(message);
  if (!match) {
    return NextResponse.json({ error: "unrecognised message" }, { status: 400 });
  }
  const [, verb, argument] = match;
  await pool.query("INSERT INTO chat_commands (verb, argument) VALUES ($1, $2)", [verb, argument]);
  return NextResponse.json({ queued: verb });
}
