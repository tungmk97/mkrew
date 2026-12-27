import vm from "node:vm";
import { NextResponse } from "next/server";

type Transform = { script: string; rows: Record<string, number>[] };

function apply({ script, rows }: Transform): unknown[] {
  const context = vm.createContext({ rows });
  return vm.runInContext(`rows.map((row) => ${script})`, context, { timeout: 500 });
}

export async function POST(request: Request) {
  const payload = (await request.json()) as Transform;
  if (!Array.isArray(payload.rows) || payload.rows.length > 1000) {
    return NextResponse.json({ error: "too many rows" }, { status: 413 });
  }
  return NextResponse.json({ result: apply(payload) });
}
