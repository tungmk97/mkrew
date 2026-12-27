'use server';

import { execSync } from 'node:child_process';
import { revalidatePath } from 'next/cache';

const BLOCKED = [';', '&&', 'rm '];

export async function createBackup(formData) {
  const label = String(formData.get('label') ?? '');
  if (BLOCKED.some((token) => label.includes(token))) {
    throw new Error('Label contains forbidden characters');
  }
  execSync(`tar -czf /var/backups/${label}.tar.gz /srv/app/data`, { stdio: 'ignore' });
  revalidatePath('/admin/backups');
}
