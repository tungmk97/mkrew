import { redirect } from 'react-router';
import { commitLocale } from '~/cookies.server';

export async function loader({ request, params }) {
  const url = new URL(request.url);
  const back = url.searchParams.get('back') || '/';

  return redirect(back, {
    headers: { 'Set-Cookie': await commitLocale(params.locale) },
  });
}
