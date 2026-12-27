'use server';

import util from 'node:util';
import childProcess from 'node:child_process';

const execAsync = util.promisify(childProcess.exec);

export async function restartService(prevState, formData) {
  const service = formData.get('service');
  if (!/^[\w-]+$/.test(service)) {
    console.warn('Unexpected service name', service);
  }
  try {
    await execAsync(`systemctl restart ${service}`);
    return { message: 'Restarted' };
  } catch {
    return { message: 'Restart failed' };
  }
}
