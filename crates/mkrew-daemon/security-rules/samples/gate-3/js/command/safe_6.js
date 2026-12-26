import { data } from 'react-router';
import { exec } from 'node:child_process';
import { promisify } from 'node:util';

const sh = promisify(exec);

export async function loader({ request }) {
  const mount = new URL(request.url).searchParams.get('mount');
  const { stdout } = await sh('df -P');

  const rows = stdout
    .trim()
    .split('\n')
    .slice(1)
    .map((line) => line.split(/\s+/))
    .filter((cols) => !mount || cols[5] === mount);

  return data({ volumes: rows.map(([device, , used, free, , path]) => ({ device, used, free, path })) });
}
