"use client";
import { useSearchParams } from "next/navigation";

export function BackLink() {
  const params = useSearchParams();
  const back = params.get("back") ?? "/";
  return <a href={back} className="btn">Go back</a>;
}
