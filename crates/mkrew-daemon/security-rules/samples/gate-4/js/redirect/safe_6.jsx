'use client';

import { useRouter, useSearchParams } from 'next/navigation';

export default function TabSwitcher({ tabs }) {
  const router = useRouter();
  const searchParams = useSearchParams();

  function select(tab) {
    const next = new URLSearchParams(searchParams);
    next.set('tab', tab);
    router.push(`/settings?${next.toString()}`);
  }

  return tabs.map((tab) => (
    <button key={tab} type="button" onClick={() => select(tab)}>
      {tab}
    </button>
  ));
}
