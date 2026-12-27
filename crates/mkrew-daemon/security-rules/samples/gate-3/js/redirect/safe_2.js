'use server';

import { redirect } from 'next/navigation';
import { signIn } from '@/lib/auth';

const LANDING = new Map([
  ['billing', '/account/billing'],
  ['projects', '/projects'],
]);

export async function login(formData) {
  const user = await signIn(formData.get('email'), formData.get('password'));
  if (!user) {
    return { error: 'Wrong email or password' };
  }
  redirect(LANDING.get(formData.get('returnTo')) ?? '/');
}
