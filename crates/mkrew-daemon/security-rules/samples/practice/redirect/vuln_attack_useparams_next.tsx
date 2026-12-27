"use client";
import { useRouter, useSearchParams } from "next/navigation";
import { use } from "react";

export default function Page(props: { searchParams: Promise<{ to: string }> }) {
  const router = useRouter();
  const { to } = use(props.searchParams);
  return <button onClick={() => router.push(to)}>Go</button>;
}
