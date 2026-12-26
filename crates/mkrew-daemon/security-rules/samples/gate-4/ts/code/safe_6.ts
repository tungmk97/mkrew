import { NextRequest, NextResponse } from "next/server";

class Evaluator {
  private readonly metrics = new Map<string, number>([
    ["clicks", 12],
    ["views", 480],
  ]);

  eval(name: string): number | undefined {
    return this.metrics.get(name);
  }
}

const evaluator = new Evaluator();

export async function GET(request: NextRequest) {
  const metric = request.nextUrl.searchParams.get("metric") ?? "views";
  const value = evaluator.eval(metric);
  if (value === undefined) {
    return NextResponse.json({ error: "unknown metric" }, { status: 404 });
  }
  return NextResponse.json({ value });
}
