'use client';

import { useSearchParams } from 'next/navigation';

export default function SearchHeading() {
  const searchParams = useSearchParams();
  const query = searchParams.get('q') ?? '';

  return (
    <header>
      <h2>
        Results for <em>{query}</em>
      </h2>
    </header>
  );
}
