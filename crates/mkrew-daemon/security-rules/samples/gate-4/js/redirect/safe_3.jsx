'use client';

import { useEffect } from 'react';
import { useSearchParams } from 'next/navigation';

const ALLOWED_ORIGINS = ['https://shop.example.com', 'https://pay.example.com'];

export default function CheckoutReturn() {
  const target = useSearchParams().get('success_url');

  useEffect(() => {
    const url = URL.canParse(target) ? new URL(target) : null;
    if (url && ALLOWED_ORIGINS.includes(url.origin)) {
      window.location.replace(url.href);
    }
  }, [target]);

  return <p>Finishing your payment…</p>;
}
