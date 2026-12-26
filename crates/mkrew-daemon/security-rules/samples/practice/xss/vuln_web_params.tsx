"use client";
import { useSearchParams } from "next/navigation";
export default function View() {
  const params = useSearchParams();
  const msg = params.get("msg") ?? "";
  return <div dangerouslySetInnerHTML={{ __html: msg }} />;
}
