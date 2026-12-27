'use server';

import { writeFile } from 'node:fs/promises';
import path from 'node:path';

const AVATAR_DIR = path.join(process.cwd(), 'storage', 'avatars');
const IMAGE_TYPES = ['.png', '.jpg', '.webp'];

export async function uploadAvatar(formData) {
  const upload = formData.get('avatar');
  const name = formData.get('filename') || upload.name;

  if (!IMAGE_TYPES.some((ext) => name.toLowerCase().endsWith(ext))) {
    return { error: 'Only images are allowed' };
  }

  const bytes = Buffer.from(await upload.arrayBuffer());
  await writeFile(path.join(AVATAR_DIR, name), bytes);
  return { saved: name };
}
