"use server";

const ALLOWED_HOSTS = new Set(["feeds.example.com", "news.example.org"]);

export async function importFeed(feedUrl: string, mirrorUrl?: string) {
  const primary = new URL(feedUrl);
  if (!ALLOWED_HOSTS.has(primary.hostname)) {
    throw new Error("Feed host is not allowed");
  }
  const target = mirrorUrl || primary.toString();
  const response = await fetch(target, { signal: AbortSignal.timeout(5000) });
  const xml = await response.text();
  return { items: xml.split("<item>").length - 1 };
}
