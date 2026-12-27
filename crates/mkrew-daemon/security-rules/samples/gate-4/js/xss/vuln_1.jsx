'use client';

import { useSearchParams } from 'next/navigation';

export default function SearchHeading() {
  const searchParams = useSearchParams();
  const query = searchParams.get('q') ?? '';

  return (
    <header>
      <h2 dangerouslySetInnerHTML={{ __html: `Results for <em>${query}</em>` }} />
    </header>
  );
}
