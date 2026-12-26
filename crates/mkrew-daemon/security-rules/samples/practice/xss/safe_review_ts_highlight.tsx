"use client";
import DOMPurify from "dompurify";
import { useSearchParams } from "next/navigation";

export function Highlight({ body }: { body: string }) {
  const q = useSearchParams().get("q") ?? "";
  const html = DOMPurify.sanitize(body.replaceAll(q, `<mark>${q}</mark>`));
  return <div dangerouslySetInnerHTML={{ __html: html }} />;
}
