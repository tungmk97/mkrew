'use client';

import { useSearchParams } from 'next/navigation';

export default function SearchBanner() {
  const searchParams = useSearchParams();
  const query = searchParams.get('q') ?? '';

  return (
    <div className="banner">
      <p dangerouslySetInnerHTML={{ __html: `Results for <strong>${query}</strong>` }} />
    </div>
  );
}
