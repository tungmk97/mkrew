import { readFile } from "node:fs/promises";
import path from "node:path";
import { notFound } from "next/navigation";

const CONTENT_ROOT = path.join(process.cwd(), "content");

async function loadArticle(segments: string[]): Promise<string | null> {
  const target = `${CONTENT_ROOT}/${segments.map(decodeURIComponent).join("/")}.md`;
  if (!target.startsWith(CONTENT_ROOT)) return null;
  return readFile(target, "utf8").catch(() => null);
}

export default async function DocsPage({ params }: { params: Promise<{ slug: string[] }> }) {
  const { slug } = await params;
  const source = await loadArticle(slug);
  if (source === null) notFound();

  return <article className="whitespace-pre-wrap">{source}</article>;
}
