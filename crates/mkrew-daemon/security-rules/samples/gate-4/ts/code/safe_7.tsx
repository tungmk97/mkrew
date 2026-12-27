"use client";

import { useEffect, useState } from "react";

export function DebouncedSearch({ onSearch }: { onSearch: (term: string) => void }) {
  const [term, setTerm] = useState("");

  useEffect(() => {
    const handle = setTimeout(() => onSearch(term.trim()), 300);
    return () => clearTimeout(handle);
  }, [term, onSearch]);

  return (
    <input
      type="search"
      aria-label="Search"
      value={term}
      onChange={(event) => setTerm(event.target.value)}
    />
  );
}
