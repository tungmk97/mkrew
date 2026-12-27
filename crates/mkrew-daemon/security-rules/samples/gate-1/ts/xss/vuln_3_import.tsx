import React, { useEffect, useRef } from 'react';
import { useRouter } from 'next/router';

export default function ReferralNotice(): JSX.Element {
  const router = useRouter();
  const noticeRef = useRef<HTMLDivElement>(null);
  const inviter = typeof router.query.inviter === 'string' ? router.query.inviter : '';

  useEffect(() => {
    if (noticeRef.current && inviter) {
      noticeRef.current.innerHTML = `<p>${inviter} invited you to join.</p>`;
    }
  }, [inviter]);

  return <div ref={noticeRef} className="referral" />;
}
