"use client";
import { useSearchParams } from "next/navigation";

export function Mail() {
  const searchParams = useSearchParams();
  const email = searchParams.get("email");
  return <a href={`mailto:${email}`}>Email us</a>;
}
