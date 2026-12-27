import { data } from 'react-router';
import { exec } from 'node:child_process';
import { promisify } from 'node:util';
import { logger } from '~/lib/logger.server';

const sh = promisify(exec);

export async function action({ request }) {
  const form = await request.formData();
  const label = form.get('label');

  if (!/^[\w-]+$/.test(label)) {
    logger.warn({ label }, 'unusual backup label');
  }

  try {
    await sh(`tar -czf /backups/${label}.tar.gz -C /srv/app uploads`);
  } catch {
    return data({ ok: false }, { status: 500 });
  }
  return data({ ok: true });
}
