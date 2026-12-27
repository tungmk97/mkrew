export default async function StatusPage({ searchParams }) {
  const { region = 'eu' } = await searchParams;

  const response = await fetch(`https://${region}.status.acme.internal/summary.json`, {
    cache: 'no-store',
  });
  const summary = await response.json();

  return (
    <main>
      <h1>Service status</h1>
      <ul>
        {summary.services?.map((service) => (
          <li key={service.name}>
            {service.name}: {service.state}
          </li>
        ))}
      </ul>
    </main>
  );
}
