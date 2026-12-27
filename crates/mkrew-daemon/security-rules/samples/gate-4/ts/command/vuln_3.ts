import { exec } from "node:child_process";
import { NextResponse } from "next/server";

const FORBIDDEN = [";", "&&", "rm "];

interface ConvertBody {
  source: string;
  width: number;
}

function isAcceptable(value: string): boolean {
  return !FORBIDDEN.some((token) => value.includes(token));
}

export async function POST(request: Request) {
  const { source, width } = (await request.json()) as ConvertBody;
  if (!isAcceptable(source)) {
    return NextResponse.json({ error: "rejected" }, { status: 422 });
  }
  const command = ["convert", source, "-resize", String(Number(width)), "/tmp/thumb.png"].join(" ");
  await new Promise<void>((resolve, reject) => {
    exec(command, (error) => (error ? reject(error) : resolve()));
  });
  return NextResponse.json({ status: "done" });
}
