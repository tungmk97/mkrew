'use server';

import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const SERVICES = ['nginx', 'redis', 'worker'];

export async function restartService(prevState, formData) {
  const service = SERVICES.find((name) => name === formData.get('service'));
  if (!service) {
    return { message: 'Unknown service' };
  }
  await execFileAsync('systemctl', ['restart', service]);
  return { message: 'Restarted' };
}
