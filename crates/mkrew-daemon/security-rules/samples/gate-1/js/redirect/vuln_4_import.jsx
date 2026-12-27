import React, { useEffect } from 'react';

export default function SessionRestored({ user }) {
  useEffect(() => {
    if (!user) return;
    const params = new URLSearchParams(window.location.search);
    const next = params.get('next');
    if (next && next.startsWith('http')) {
      window.location.assign(next);
    }
  }, [user]);

  return (
    <div role="status">
      <p>Restoring your session…</p>
    </div>
  );
}
