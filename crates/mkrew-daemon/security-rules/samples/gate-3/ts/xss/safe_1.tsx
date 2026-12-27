"use client";

import { useSearchParams } from "next/navigation";

export function SearchBanner() {
  const params = useSearchParams();
  const term = params.get("q") ?? "";

  return (
    <div className="banner">
      <p>
        Results for <strong>{term}</strong>
      </p>
    </div>
  );
}
