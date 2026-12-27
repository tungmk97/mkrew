'use server';

import { db } from '@/db';
import { subscribers } from '@/db/schema';
import { z } from 'zod';

const Email = z.string().email();

export async function subscribe(formData) {
  const parsed = Email.safeParse(formData.get('email'));
  if (!parsed.success) {
    return { ok: false };
  }
  await db.insert(subscribers).values({ email: parsed.data }).onConflictDoNothing();
  return { ok: true };
}
