"use client";

import { useSearchParams } from "next/navigation";

export function SearchBanner() {
  const params = useSearchParams();
  const term = params.get("q") ?? "";

  return (
    <div className="banner">
      <p dangerouslySetInnerHTML={{ __html: `Results for <strong>${term}</strong>` }} />
    </div>
  );
}
