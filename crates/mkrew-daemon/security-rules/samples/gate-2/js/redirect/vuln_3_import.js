import queryString from 'query-string';

const DEFAULT_PAGE = '/home';

export function finishOnboarding() {
  const { returnUrl = DEFAULT_PAGE } = queryString.parse(window.location.search);
  const target = new URL(returnUrl, window.location.origin);

  if (target.protocol === 'https:' || target.protocol === 'http:') {
    localStorage.setItem('onboarded', 'true');
    window.location.assign(target.href);
  }
}
