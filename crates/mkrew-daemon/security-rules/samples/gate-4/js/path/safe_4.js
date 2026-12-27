'use server';

import { writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import path from 'node:path';

const EXTENSIONS = new Map([
  ['image/png', '.png'],
  ['image/jpeg', '.jpg'],
]);

export async function uploadAvatar(formData) {
  const file = formData.get('avatar');
  const extension = EXTENSIONS.get(file.type);
  if (!extension) {
    return { error: 'Only PNG or JPEG images' };
  }
  const filename = `${randomUUID()}${extension}`;
  await writeFile(path.join(process.cwd(), 'public/avatars', filename), Buffer.from(await file.arrayBuffer()));
  return { url: `/avatars/${filename}` };
}
