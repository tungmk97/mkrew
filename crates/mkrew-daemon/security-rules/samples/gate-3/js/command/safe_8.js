'use server';

import { fork } from 'node:child_process';
import path from 'node:path';

const WORKER = path.join(process.cwd(), 'workers', 'report.js');

export async function queueReport(formData) {
  const title = String(formData.get('title') ?? '').slice(0, 120);
  const month = Number(formData.get('month'));

  const worker = fork(WORKER, [], { stdio: 'ignore', detached: true });
  worker.send({ title, month });
  worker.unref();

  return { queued: true };
}
