'use client';

import { useEffect } from 'react';
import { useSearchParams } from 'next/navigation';

export default function CheckoutReturn() {
  const params = useSearchParams();
  const target = params.get('success_url');

  useEffect(() => {
    if (target && /^https?:\/\//i.test(target)) {
      window.location.replace(target);
    }
  }, [target]);

  return <p>Finishing your payment…</p>;
}
