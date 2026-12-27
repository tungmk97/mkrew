import { redirect } from 'react-router-dom';
import { signIn } from '../services/session';

export async function loginAction({ request }) {
  const form = await request.formData();
  const ok = await signIn(form.get('email'), form.get('password'));
  if (!ok) {
    return { error: 'Invalid credentials' };
  }
  const from = new URL(request.url).searchParams.get('from') || '/';
  if (!/^(\/|https?:)/i.test(from)) {
    return redirect('/');
  }
  return redirect(from);
}
