'use client';

import { useEffect } from 'react';
import { useSearchParams } from 'next/navigation';

export default function CheckoutReturn() {
  const params = useSearchParams();

  useEffect(() => {
    const target = params.get('continue');
    if (!target) return;
    const url = new URL(target, window.location.origin);
    if (url.protocol === 'https:' && url.href.includes('shop.acme.com')) {
      window.location.replace(url.href);
    }
  }, [params]);

  return <p>Finishing your order…</p>;
}
