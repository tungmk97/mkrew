import { NextRequest, NextResponse } from "next/server";

type Metric = { clicks: number; views: number };

const SAMPLE: Metric = { clicks: 12, views: 480 };

class FormulaEngine {
  compile(formula: string): (metric: Metric) => number {
    return Function("m", `with (m) { return ${formula}; }`) as (metric: Metric) => number;
  }
}

export async function POST(request: NextRequest) {
  const { formula } = (await request.json()) as { formula: string };
  if (!/(clicks|views)/.test(formula)) {
    return NextResponse.json({ error: "formula must use a metric" }, { status: 400 });
  }
  const result = new FormulaEngine().compile(formula)(SAMPLE);
  return NextResponse.json({ result });
}
