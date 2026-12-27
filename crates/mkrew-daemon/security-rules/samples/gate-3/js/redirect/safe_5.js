import { redirect } from 'react-router';
import { commitLocale } from '~/cookies.server';

const RETURN_PATHS = new Set(['/', '/pricing', '/docs']);

export async function loader({ request, params }) {
  const back = new URL(request.url).searchParams.get('back');

  return redirect(RETURN_PATHS.has(back) ? back : '/', {
    headers: { 'Set-Cookie': await commitLocale(params.locale) },
  });
}
