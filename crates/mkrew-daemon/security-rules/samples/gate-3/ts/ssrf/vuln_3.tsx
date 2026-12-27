interface PageProps {
  searchParams: Promise<{ feed?: string }>;
}

const BLOCKED_HOSTS = ["localhost", "127.0.0.1"];

async function loadFeed(address: string): Promise<{ title: string }[]> {
  const { hostname } = new URL(address);
  if (BLOCKED_HOSTS.includes(hostname)) return [];
  const res = await fetch(address, { cache: "no-store" });
  return res.json();
}

export default async function FeedPage({ searchParams }: PageProps) {
  const { feed } = await searchParams;
  const items = feed ? await loadFeed(feed) : [];

  return (
    <ul>
      {items.map((item) => (
        <li key={item.title}>{item.title}</li>
      ))}
    </ul>
  );
}
