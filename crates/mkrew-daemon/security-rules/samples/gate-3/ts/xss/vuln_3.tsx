import { marked } from "marked";

type Props = {
  searchParams: Promise<{ draft?: string }>;
};

export default async function PreviewPage({ searchParams }: Props) {
  const { draft = "" } = await searchParams;
  const rendered = await marked.parse(draft);

  return (
    <article className="prose">
      <div dangerouslySetInnerHTML={{ __html: rendered }} />
    </article>
  );
}
