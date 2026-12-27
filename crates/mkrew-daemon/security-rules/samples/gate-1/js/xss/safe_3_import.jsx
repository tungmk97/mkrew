import React, { useMemo } from 'react';
import DOMPurify from 'dompurify';
import { useSearchParams } from 'react-router-dom';

export default function Banner() {
  const [params] = useSearchParams();
  const raw = params.get('banner') ?? '';

  const markup = useMemo(
    () => ({ __html: DOMPurify.sanitize(raw, { ALLOWED_TAGS: ['b', 'i', 'em', 'strong'] }) }),
    [raw],
  );

  if (!raw) return null;

  return <aside className="banner" dangerouslySetInnerHTML={markup} />;
}
