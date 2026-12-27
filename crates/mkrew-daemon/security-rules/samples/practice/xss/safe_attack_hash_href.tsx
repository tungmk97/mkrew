"use client";
import { useSearchParams } from "next/navigation";

export function Jump() {
  const searchParams = useSearchParams();
  const section = searchParams.get("section");
  return <a href={`#${section}`}>Jump</a>;
}
