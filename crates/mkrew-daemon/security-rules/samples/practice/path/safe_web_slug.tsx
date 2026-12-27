import fs from "fs";
export default async function Page({ params }: { params: Promise<{ slug: string }> }) {
  const { slug } = await params;
  if (!/^[a-z0-9-]+$/.test(slug)) notFound();
  const md = fs.readFileSync(`posts/${slug}.md`, "utf8");
  return <pre>{md}</pre>;
}
