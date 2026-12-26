async function getStatus(region) {
  const response = await fetch(`https://${region}.status.example.com/health`, {
    next: { revalidate: 30 },
  });
  return response.json();
}

export default async function StatusPage({ params }) {
  const { region } = await params;
  const status = await getStatus(decodeURIComponent(region));

  return (
    <main>
      <h1>Service status</h1>
      <p>{status.message}</p>
    </main>
  );
}
