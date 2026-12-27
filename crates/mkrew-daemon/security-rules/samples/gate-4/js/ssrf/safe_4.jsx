import { notFound } from 'next/navigation';

const ENDPOINTS = {
  us: 'https://us.status.example.com/health',
  eu: 'https://eu.status.example.com/health',
  ap: 'https://ap.status.example.com/health',
};

export default async function StatusPage({ params }) {
  const { region } = await params;
  if (!Object.hasOwn(ENDPOINTS, region)) notFound();

  const status = await fetch(ENDPOINTS[region]).then((r) => r.json());

  return (
    <main>
      <h1>Service status</h1>
      <p>{status.message}</p>
    </main>
  );
}
