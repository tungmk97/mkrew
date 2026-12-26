import fs from 'node:fs/promises';
import path from 'node:path';
import { notFound } from 'next/navigation';

export default async function ArticlePage({ params }) {
  const { slug } = await params;
  const entries = await fs.readdir('content/articles');
  const match = entries.find((entry) => entry === `${slug}.md`);
  if (!match) notFound();

  const text = await fs.readFile(path.join('content/articles', match), 'utf8');

  return <article className="prose whitespace-pre-wrap">{text}</article>;
}
