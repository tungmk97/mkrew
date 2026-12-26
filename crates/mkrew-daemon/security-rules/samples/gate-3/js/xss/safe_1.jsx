'use client';

import { useSearchParams } from 'next/navigation';

export default function SearchBanner() {
  const searchParams = useSearchParams();
  const query = searchParams.get('q') ?? '';

  return (
    <div className="banner">
      <p>
        Results for <strong>{query}</strong>
      </p>
    </div>
  );
}
