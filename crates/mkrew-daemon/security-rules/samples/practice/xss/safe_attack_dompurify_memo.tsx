"use client";
import DOMPurify from "isomorphic-dompurify";
import { useSearchParams } from "next/navigation";
import { useMemo } from "react";

export function Msg() {
  const searchParams = useSearchParams();
  const html = useMemo(() => DOMPurify.sanitize(searchParams.get("m") ?? ""), [searchParams]);
  return <div dangerouslySetInnerHTML={{ __html: html }} />;
}
