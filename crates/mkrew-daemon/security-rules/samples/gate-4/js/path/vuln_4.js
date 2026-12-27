'use server';

import { writeFile } from 'node:fs/promises';
import path from 'node:path';

const ALLOWED_TYPES = ['image/png', 'image/jpeg'];

export async function uploadAvatar(formData) {
  const file = formData.get('avatar');
  if (!ALLOWED_TYPES.includes(file.type)) {
    return { error: 'Only PNG or JPEG images' };
  }
  const bytes = Buffer.from(await file.arrayBuffer());
  const destination = path.join(process.cwd(), 'public/avatars', file.name);
  await writeFile(destination, bytes);
  return { url: `/avatars/${encodeURIComponent(file.name)}` };
}
