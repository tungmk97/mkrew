"use client";
import { usePathname, useSearchParams } from "next/navigation";

export function PageLink({ page }: { page: number }) {
  const pathname = usePathname();
  const searchParams = useSearchParams();
  const next = new URLSearchParams(searchParams.toString());
  next.set("page", String(page));
  return <a href={`${pathname}?${next.toString()}`}>{page}</a>;
}
