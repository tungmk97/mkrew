"use client";
export default function View() {
  const params = useSearchParams();
  const html = DOMPurify.sanitize(params.get("q") ?? "");
  return <div dangerouslySetInnerHTML={{ __html: html }} />;
}
