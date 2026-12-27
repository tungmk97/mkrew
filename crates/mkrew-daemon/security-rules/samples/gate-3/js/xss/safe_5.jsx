'use client';

import { useSearchParams } from 'next/navigation';

function toWebUrl(value) {
  try {
    const url = new URL(value);
    return ['http:', 'https:'].includes(url.protocol) ? url.href : null;
  } catch {
    return null;
  }
}

export default function AuthorCard({ author }) {
  const params = useSearchParams();
  const website = toWebUrl(params.get('website') ?? author.website);

  return (
    <div className="card">
      <h3>{author.name}</h3>
      {website && <a href={website}>Visit website</a>}
    </div>
  );
}
