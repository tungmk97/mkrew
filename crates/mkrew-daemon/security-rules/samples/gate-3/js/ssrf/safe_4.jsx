import { notFound } from 'next/navigation';

class CmsClient {
  constructor(base) {
    this.base = base;
  }

  async entry(slug) {
    const response = await fetch(`${this.base}/entries/${slug}`, { next: { revalidate: 60 } });
    return response.ok ? response.json() : null;
  }
}

const cms = new CmsClient('https://cms.acme.com/v2');

export default async function ArticlePage({ params }) {
  const { slug } = await params;
  if (!/^[a-z0-9-]+$/.test(slug)) notFound();
  const entry = await cms.entry(slug);
  if (!entry) notFound();
  return <h1>{entry.title}</h1>;
}
