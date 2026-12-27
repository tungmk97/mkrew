import React, { useEffect } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';

const STEPS: Record<string, string> = {
  profile: '/onboarding/profile',
  invite: '/onboarding/invite',
};

export default function ResumeOnboarding(): JSX.Element {
  const navigate = useNavigate();
  const [params] = useSearchParams();

  useEffect(() => {
    const step = params.get('step') ?? '';
    navigate(Object.hasOwn(STEPS, step) ? STEPS[step] : '/onboarding', { replace: true });
  }, [navigate, params]);

  return <p>Loading your progress…</p>;
}
