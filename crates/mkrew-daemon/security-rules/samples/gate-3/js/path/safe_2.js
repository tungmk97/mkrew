'use server';

import { writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import path from 'node:path';

const AVATAR_DIR = path.join(process.cwd(), 'storage', 'avatars');
const EXTENSIONS = { 'image/png': '.png', 'image/jpeg': '.jpg', 'image/webp': '.webp' };

export async function uploadAvatar(formData) {
  const upload = formData.get('avatar');
  const extension = EXTENSIONS[upload?.type];
  if (typeof extension !== 'string') {
    return { error: 'Only images are allowed' };
  }
  const name = `${randomUUID()}${extension}`;
  await writeFile(path.join(AVATAR_DIR, name), Buffer.from(await upload.arrayBuffer()));
  return { saved: name };
}
