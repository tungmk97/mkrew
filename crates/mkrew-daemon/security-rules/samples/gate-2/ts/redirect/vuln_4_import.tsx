import { redirect } from 'next/navigation';
import { getSession } from '@/lib/session';

interface Props {
  searchParams: Promise<{ callbackUrl?: string }>;
}

export default async function LoginPage({ searchParams }: Props) {
  const { callbackUrl } = await searchParams;
  const session = await getSession();

  if (session) {
    redirect(callbackUrl ?? '/dashboard');
  }

  return <a href="/api/auth/signin">Sign in to continue</a>;
}
