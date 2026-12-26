import { redirect } from 'next/navigation';
import { recordClick } from '@/lib/analytics';

export default async function OutboundPage({ searchParams }) {
  const { url, campaign } = await searchParams;

  if (!url || !/^https?:\/\//.test(url)) {
    return <p>This link is no longer available.</p>;
  }

  await recordClick({ url, campaign });
  redirect(url);
}
