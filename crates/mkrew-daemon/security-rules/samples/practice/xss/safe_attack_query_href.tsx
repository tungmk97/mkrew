"use client";
import { useSearchParams, usePathname } from "next/navigation";

export function Pager() {
  const searchParams = useSearchParams();
  const q = searchParams.get("q");
  return <a href={`?q=${q}&page=2`}>Next</a>;
}
