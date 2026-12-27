"use client";
import { use } from "react";

export default function Page({ searchParams }: { searchParams: Promise<{ msg: string }> }) {
  const { msg } = use(searchParams);
  return <div dangerouslySetInnerHTML={{ __html: msg }} />;
}
