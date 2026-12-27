import { readFile } from 'node:fs/promises';
import { notFound } from 'next/navigation';
import ReactMarkdown from 'react-markdown';

const CONTENT = '/srv/site/content';

export default async function DocPage({ searchParams }) {
  const { page = 'index.md' } = await searchParams;
  const fullPath = `${CONTENT}/${page}`;

  if (!fullPath.startsWith(CONTENT)) notFound();

  let source;
  try {
    source = await readFile(fullPath, 'utf8');
  } catch {
    notFound();
  }
  return <ReactMarkdown>{source}</ReactMarkdown>;
}
