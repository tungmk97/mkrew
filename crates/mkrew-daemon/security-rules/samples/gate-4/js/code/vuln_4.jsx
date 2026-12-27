import vm from 'node:vm';

function applyRule(rule) {
  const context = vm.createContext({ orders: 12, revenue: 4800 });
  return vm.runInContext(rule, context, { timeout: 500 });
}

export default async function MetricsPage({ searchParams }) {
  const { rule = 'revenue / orders' } = await searchParams;
  const value = applyRule(rule);

  return (
    <main>
      <h1>Custom metric</h1>
      <output>{String(value)}</output>
    </main>
  );
}
