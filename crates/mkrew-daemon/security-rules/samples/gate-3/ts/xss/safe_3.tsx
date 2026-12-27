import DOMPurify from "isomorphic-dompurify";
import { marked } from "marked";

export default async function PreviewPage({ searchParams }: { searchParams: Promise<{ draft?: string }> }) {
  const { draft = "" } = await searchParams;
  const rendered = DOMPurify.sanitize(await marked.parse(draft));

  return (
    <article className="prose">
      <div dangerouslySetInnerHTML={{ __html: rendered }} />
    </article>
  );
}
