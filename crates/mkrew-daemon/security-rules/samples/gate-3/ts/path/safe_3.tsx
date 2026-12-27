import fs from "node:fs/promises";
import path from "node:path";
import { notFound } from "next/navigation";

const GUIDES = path.join(process.cwd(), "guides");

export default async function GuidePage({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = await params;
  const files = await fs.readdir(GUIDES);
  const match = files.find((file) => file === `${slug}.md`);
  if (!match) notFound();
  const content = await fs.readFile(path.join(GUIDES, match), "utf8");

  return (
    <main>
      <pre>{content}</pre>
    </main>
  );
}
