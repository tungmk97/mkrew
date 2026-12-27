'use server';

import { execFileSync } from 'node:child_process';
import { revalidatePath } from 'next/cache';
import { z } from 'zod';

const schema = z.object({
  label: z.string().regex(/^[a-z0-9_-]{1,40}$/),
});

export async function createBackup(formData) {
  const { label } = schema.parse({ label: formData.get('label') });
  execFileSync('tar', ['-czf', `/var/backups/${label}.tar.gz`, '/srv/app/data']);
  revalidatePath('/admin/backups');
}
