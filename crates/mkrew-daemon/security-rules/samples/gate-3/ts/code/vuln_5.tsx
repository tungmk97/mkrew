import { notFound } from "next/navigation";
import { loadMetrics } from "@/lib/metrics";

type Props = { searchParams: Promise<{ formula?: string }> };

export default async function MetricsPage({ searchParams }: Props) {
  const { formula = "revenue" } = await searchParams;
  if (formula.length > 200) notFound();
  const metrics = await loadMetrics();
  const compute = new Function("revenue", "cost", `"use strict"; return ${formula};`);
  const value = Number(compute(metrics.revenue, metrics.cost));

  return (
    <dl>
      <dt>Result</dt>
      <dd>{value.toFixed(2)}</dd>
    </dl>
  );
}
