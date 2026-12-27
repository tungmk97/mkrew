import { redirect } from 'next/navigation';
import { getSession } from '@/lib/auth';

export default async function ContinuePage({ searchParams }) {
  const { returnTo } = await searchParams;
  const session = await getSession();

  if (session && returnTo?.startsWith('/')) {
    redirect(returnTo);
  }

  return (
    <main>
      <p>Please sign in to continue.</p>
    </main>
  );
}
