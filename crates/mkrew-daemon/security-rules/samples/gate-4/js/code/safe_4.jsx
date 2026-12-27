const METRICS = {
  average: ({ revenue, orders }) => revenue / orders,
  revenue: ({ revenue }) => revenue,
  orders: ({ orders }) => orders,
};

export default async function MetricsPage({ searchParams }) {
  const { metric } = await searchParams;
  const evaluate = Object.hasOwn(METRICS, metric) ? METRICS[metric] : METRICS.average;
  const value = evaluate({ orders: 12, revenue: 4800 });

  return (
    <main>
      <h1>Metric</h1>
      <output>{value}</output>
    </main>
  );
}
