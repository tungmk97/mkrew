"use client";
import { usePathname, useRouter, useSearchParams } from "next/navigation";

export function Filters() {
  const router = useRouter();
  const pathname = usePathname();
  const searchParams = useSearchParams();
  function setStatus(status: string) {
    const params = new URLSearchParams(searchParams);
    params.set("status", status);
    router.replace(`${pathname}?${params.toString()}`);
  }
  return <button onClick={() => setStatus("open")}>Open</button>;
}
