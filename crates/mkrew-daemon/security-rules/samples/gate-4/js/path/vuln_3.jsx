import fs from 'node:fs/promises';
import path from 'node:path';
import { notFound } from 'next/navigation';

async function loadArticle(slug) {
  const location = path.resolve('content/articles', ...slug.map(decodeURIComponent));
  try {
    return await fs.readFile(location, 'utf8');
  } catch {
    return null;
  }
}

export default async function ArticlePage({ params }) {
  const { slug } = await params;
  const text = await loadArticle(slug);
  if (text === null) notFound();

  return <article className="prose whitespace-pre-wrap">{text}</article>;
}
