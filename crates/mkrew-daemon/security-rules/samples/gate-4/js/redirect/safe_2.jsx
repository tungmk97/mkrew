import { redirect } from 'next/navigation';
import { getSession } from '@/lib/auth';

const DESTINATIONS = {
  billing: '/account/billing',
  orders: '/account/orders',
  profile: '/account/profile',
};

export default async function ContinuePage({ searchParams }) {
  const { to } = await searchParams;
  if (await getSession()) {
    redirect(Object.hasOwn(DESTINATIONS, to) ? DESTINATIONS[to] : '/account');
  }

  return <p>Please sign in to continue.</p>;
}
