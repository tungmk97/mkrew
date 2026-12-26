const FEED_HOSTS = new Set(["news.example.com", "blog.example.com"]);

async function loadFeed(address: string): Promise<{ title: string }[]> {
  const url = new URL(address);
  if (url.protocol !== "https:" || !FEED_HOSTS.has(url.hostname)) return [];
  const res = await fetch(url, { cache: "no-store", redirect: "error" });
  return res.json();
}

export default async function FeedPage({ searchParams }: { searchParams: Promise<{ feed?: string }> }) {
  const { feed } = await searchParams;
  const items = feed && URL.canParse(feed) ? await loadFeed(feed) : [];

  return (
    <ul>
      {items.map((item) => (
        <li key={item.title}>{item.title}</li>
      ))}
    </ul>
  );
}
