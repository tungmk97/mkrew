import { marked } from "marked";

export default async function Preview({ searchParams }: { searchParams: Promise<{ md: string }> }) {
  const params = await searchParams;
  const html = await marked.parse(params.md);
  return <article className="prose" dangerouslySetInnerHTML={{ __html: html }} />;
}
