'use client';

import { useEffect, useRef } from 'react';
import { useSearchParams } from 'next/navigation';

export default function PromoStrip() {
  const params = useSearchParams();
  const strip = useRef(null);

  useEffect(() => {
    const label = params.get('promo') ?? '';
    if (label.toLowerCase().includes('<script')) return;
    strip.current?.insertAdjacentHTML('beforeend', `<span class="tag">${label}</span>`);
  }, [params]);

  return <div ref={strip} className="promo-strip" />;
}
