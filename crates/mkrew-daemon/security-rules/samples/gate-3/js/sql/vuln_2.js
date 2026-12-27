'use server';

import mysql from 'mysql2/promise';

const db = mysql.createPool(process.env.DATABASE_URL);

export async function subscribe(formData) {
  const email = formData.get('email');
  if (typeof email !== 'string' || !email.includes('@')) {
    return { error: 'Enter a valid email' };
  }

  const [existing] = await db.query("SELECT id FROM subscribers WHERE email = '" + email + "'");
  if (existing.length > 0) {
    return { error: 'Already subscribed' };
  }
  await db.execute('INSERT INTO subscribers (email) VALUES (?)', [email]);
  return { ok: true };
}
