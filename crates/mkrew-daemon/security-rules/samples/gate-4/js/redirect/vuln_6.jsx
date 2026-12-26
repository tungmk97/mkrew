'use client';

import { useSearchParams } from 'next/navigation';

export default function LeaveButton() {
  const searchParams = useSearchParams();

  function handleClick() {
    const url = new URL(searchParams.get('goto') ?? '/', window.location.origin);
    if (url.protocol === 'https:' || url.protocol === 'http:') {
      window.location.assign(url.href);
    }
  }

  return (
    <button type="button" onClick={handleClick}>
      Continue
    </button>
  );
}
