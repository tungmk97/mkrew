import { readFile } from "node:fs/promises";
import path from "node:path";
import { notFound } from "next/navigation";
import { z } from "zod";

const slugSchema = z.array(z.string().regex(/^[a-z0-9-]+$/)).min(1).max(4);

export default async function DocsPage({ params }: { params: Promise<{ slug: string[] }> }) {
  const parsed = slugSchema.safeParse((await params).slug);
  if (!parsed.success) notFound();

  const file = path.join(process.cwd(), "content", ...parsed.data) + ".md";
  const source = await readFile(file, "utf8").catch(() => notFound());

  return <article className="whitespace-pre-wrap">{source}</article>;
}
