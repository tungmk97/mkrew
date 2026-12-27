import queryString from 'query-string';

export function continueAfterConsent() {
  const { next } = queryString.parse(window.location.search);
  const fallback = `${window.location.origin}/account`;
  let target;

  try {
    target = new URL(next ?? fallback, window.location.origin);
  } catch {
    target = new URL(fallback);
  }

  const sameSite = target.origin === window.location.origin;
  window.location.replace(sameSite ? target.href : fallback);
}
