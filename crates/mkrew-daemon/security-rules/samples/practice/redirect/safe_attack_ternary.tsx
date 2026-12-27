"use client";
import { useRouter, useSearchParams } from "next/navigation";

export function Done() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const next = searchParams.get("next");
  const target = next?.startsWith("/") && !next.startsWith("//") ? next : "/";
  return <button onClick={() => router.push(target)}>Go</button>;
}
