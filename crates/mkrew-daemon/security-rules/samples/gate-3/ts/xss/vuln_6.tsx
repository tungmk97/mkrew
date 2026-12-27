"use client";

import { useQuery } from "@tanstack/react-query";
import DOMPurify from "dompurify";
import { useParams } from "next/navigation";

export function ProductDescription() {
  const { id } = useParams<{ id: string }>();
  const ref = new URLSearchParams(typeof window === "undefined" ? "" : window.location.search).get("ref") ?? "";
  const product = useQuery({
    queryKey: ["product", id],
    queryFn: async (): Promise<{ description: string }> => (await fetch(`/api/products/${encodeURIComponent(id)}`)).json(),
  });

  const description = DOMPurify.sanitize(product.data?.description ?? "");
  const footer = `<small>Referred by ${ref}</small>`;

  return <div dangerouslySetInnerHTML={{ __html: description + footer }} />;
}
