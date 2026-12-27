"use client";

import { useSearchParams } from "next/navigation";

export function SearchSummary({ total }: { total: number }) {
  const query = useSearchParams().get("q") ?? "";

  return (
    <header>
      <p
        dangerouslySetInnerHTML={{
          __html: `${total} results for <strong>${query}</strong>`,
        }}
      />
    </header>
  );
}
