import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { notFound } from 'next/navigation';
import ReactMarkdown from 'react-markdown';

const CONTENT = path.join(process.cwd(), 'content');
const SLUG = /^[a-z0-9-]+$/;

export default async function DocPage({ params }) {
  const { slug } = await params;
  if (!SLUG.test(slug)) notFound();

  let source;
  try {
    source = await readFile(path.join(CONTENT, `${slug}.md`), 'utf8');
  } catch {
    notFound();
  }
  return <ReactMarkdown>{source}</ReactMarkdown>;
}
