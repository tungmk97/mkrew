import fs from "fs";
export default async function Page({ params }: { params: { slug: string } }) {
  const md = fs.readFileSync(`posts/${params.slug}.md`, "utf8");
  return <pre>{md}</pre>;
}
