import { codeToHtml } from "shiki";

export default async function Page({ searchParams }: { searchParams: Promise<{ code: string }> }) {
  const { code } = await searchParams;
  const html = await codeToHtml(code, { lang: "ts", theme: "nord" });
  return <div dangerouslySetInnerHTML={{ __html: html }} />;
}
