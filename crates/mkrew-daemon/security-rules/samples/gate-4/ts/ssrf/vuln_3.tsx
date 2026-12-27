import { notFound } from "next/navigation";

type Preview = { title: string; summary: string };

async function loadPreview(host: string): Promise<Preview | null> {
  if (host.includes("localhost") || host.startsWith("127.")) return null;
  const response = await fetch(`http://${host}/meta.json`, { cache: "no-store" });
  return response.ok ? response.json() : null;
}

export default async function SitePreview({ params }: { params: Promise<{ host: string }> }) {
  const { host } = await params;
  const preview = await loadPreview(decodeURIComponent(host));
  if (!preview) notFound();

  return (
    <article>
      <h1>{preview.title}</h1>
      <p>{preview.summary}</p>
    </article>
  );
}
