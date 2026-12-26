"use client";

import { useQuery } from "@tanstack/react-query";

type Row = { id: string; title: string };

function buildQuery(filters: Record<string, string>): string {
  const params = new URLSearchParams(filters);
  params.set("select", "id,title");
  return params.toString();
}

export function useArticleSearch(term: string, author: string) {
  return useQuery({
    queryKey: ["articles", term, author],
    enabled: term.length > 1,
    queryFn: async (): Promise<Row[]> => {
      const response = await fetch(`/api/articles?${buildQuery({ term, author })}`);
      if (!response.ok) throw new Error("Search failed");
      return response.json();
    },
  });
}
