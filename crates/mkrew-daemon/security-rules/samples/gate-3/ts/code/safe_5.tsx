import { loadMetrics } from "@/lib/metrics";

type Metrics = { revenue: number; cost: number };

const formulas = new Map<string, (m: Metrics) => number>([
  ["margin", (m) => (m.revenue - m.cost) / m.revenue],
  ["profit", (m) => m.revenue - m.cost],
]);

export default async function MetricsPage({ searchParams }: { searchParams: Promise<{ formula?: string }> }) {
  const { formula = "profit" } = await searchParams;
  const evaluate = formulas.get(formula) ?? ((m: Metrics) => m.revenue);
  const value = evaluate(await loadMetrics());

  return <output>{value.toFixed(2)}</output>;
}
