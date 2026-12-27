'use client';

import { useEffect } from 'react';
import { useSearchParams } from 'next/navigation';

export default function CheckoutReturn() {
  const params = useSearchParams();

  useEffect(() => {
    const url = new URL(params.get('continue') ?? '/orders', window.location.origin);
    const sameSite = url.origin === window.location.origin;
    window.location.replace(sameSite ? url.href : '/orders');
  }, [params]);

  return <p>Finishing your order…</p>;
}
