'use server';

import { prisma } from '@/lib/prisma';

export async function subscribe(formData) {
  const email = String(formData.get('email') ?? '').trim().toLowerCase();
  if (!email.includes('@')) {
    return { error: 'Enter a valid email' };
  }

  const existing = await prisma.$queryRaw`SELECT id FROM "Subscriber" WHERE email = ${email}`;
  if (existing.length > 0) {
    return { error: 'Already subscribed' };
  }
  await prisma.subscriber.create({ data: { email } });
  return { ok: true };
}
