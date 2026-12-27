import { useEffect } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';

const PAGES: Record<string, string> = {
  inbox: '/mail/inbox',
  calendar: '/calendar',
  files: '/drive',
};

export function LandingRedirect() {
  const navigate = useNavigate();
  const [params] = useSearchParams();

  useEffect(() => {
    const view = params.get('view') ?? '';
    navigate(Object.hasOwn(PAGES, view) ? PAGES[view] : '/', { replace: true });
  }, [navigate, params]);

  return <p>Loading…</p>;
}
