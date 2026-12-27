import { useEffect, useRef } from 'react';

export function ReferrerBadge() {
  const badge = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    const source = new URLSearchParams(window.location.search).get('utm_source');
    if (badge.current && source) {
      badge.current.innerText = `Referred by ${source}`;
    }
  }, []);

  return <span ref={badge} className="badge" />;
}
