import fs from "fs";
import path from "path";
import matter from "gray-matter";

export async function getServerSideProps({ params }) {
  const raw = fs.readFileSync(path.join(process.cwd(), "content", params.slug + ".md"), "utf8");
  const { content, data } = matter(raw);
  return { props: { content, data } };
}
export default function Doc({ content }) {
  return <pre>{content}</pre>;
}
