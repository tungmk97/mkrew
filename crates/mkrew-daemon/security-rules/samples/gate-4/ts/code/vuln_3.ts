import vm from "node:vm";
import { NextResponse } from "next/server";

interface TransformRequest {
  script: string;
  rows: Record<string, unknown>[];
}

export async function POST(request: Request) {
  const { script, rows } = (await request.json()) as TransformRequest;
  if (script.includes("require") || script.includes("process")) {
    return NextResponse.json({ error: "forbidden keyword" }, { status: 403 });
  }
  const sandbox = vm.createContext({ rows });
  const output: unknown = vm.runInContext(script, sandbox, { timeout: 500 });
  return NextResponse.json({ output });
}
