'use server';

import { sql } from 'drizzle-orm';
import { db } from '@/db';

const escapeQuotes = (value) => value.replace("'", "''");

export async function subscribe(formData) {
  const email = String(formData.get('email'));
  if (!email.includes('@')) {
    return { ok: false };
  }
  await db.execute(
    sql.raw(`INSERT INTO subscribers (email) VALUES ('${escapeQuotes(email)}')`),
  );
  return { ok: true };
}
