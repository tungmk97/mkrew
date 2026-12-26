import React from 'react';
import { useSearchParams } from 'react-router-dom';

export default function EmptyState() {
  const [params] = useSearchParams();
  const keyword = params.get('keyword') ?? '';

  const message = {
    __html: `Nothing found for <strong>${keyword}</strong>. Try another term.`,
  };

  return (
    <section className="empty-state">
      <h2>No results</h2>
      <p dangerouslySetInnerHTML={message} />
    </section>
  );
}
