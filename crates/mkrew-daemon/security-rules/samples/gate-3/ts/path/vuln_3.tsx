import fs from "node:fs/promises";
import { notFound } from "next/navigation";

type Props = { params: Promise<{ slug: string[] }> };

export default async function GuidePage({ params }: Props) {
  const { slug } = await params;
  const relative = slug.map(decodeURIComponent).join("/");
  const source = await fs.readFile(`./guides/${relative}.md`, "utf8").catch(() => null);
  if (source === null) notFound();
  const [heading, ...body] = source.split("\n");

  return (
    <main>
      <h1>{heading.replace(/^#\s*/, "")}</h1>
      <pre>{body.join("\n")}</pre>
    </main>
  );
}
