import React from 'react';
import { useSearchParams } from 'next/navigation';

export default function ResultsHeading({ total }: { total: number }): JSX.Element {
  const searchParams = useSearchParams();
  const query = searchParams.get('q') ?? '';

  return (
    <header>
      <h1>
        {total} results for <mark>{query}</mark>
      </h1>
      <input type="search" name="q" defaultValue={query} />
    </header>
  );
}
