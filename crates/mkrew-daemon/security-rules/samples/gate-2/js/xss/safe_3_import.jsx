import React from 'react';
import DOMPurify from 'dompurify';
import { useLocation } from 'react-router-dom';

export default function ReleaseNotes() {
  const { hash } = useLocation();
  const markup = decodeURIComponent(hash.slice(1));
  const html = DOMPurify.sanitize(markup, { USE_PROFILES: { html: true } });

  return (
    <article className="release-notes">
      <div dangerouslySetInnerHTML={{ __html: html }} />
    </article>
  );
}
