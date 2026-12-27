'use server';

import { redirect } from 'next/navigation';
import { signIn } from '@/lib/auth';

export async function login(formData) {
  const user = await signIn(formData.get('email'), formData.get('password'));
  if (!user) {
    return { error: 'Wrong email or password' };
  }

  const returnTo = String(formData.get('returnTo') || '/');
  redirect(returnTo.startsWith('/') ? returnTo : '/');
}
