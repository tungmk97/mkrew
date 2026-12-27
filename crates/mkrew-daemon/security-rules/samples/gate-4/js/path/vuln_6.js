import fs from 'node:fs/promises';
import path from 'node:path';

const LOG_ROOT = '/var/log/myapp';

export default async function handler(req, res) {
  const requested = path.join(LOG_ROOT, String(req.query.name));
  const content = await fs.readFile(requested, 'utf8').catch(() => null);

  if (!path.resolve(requested).startsWith(LOG_ROOT + path.sep)) {
    console.warn('Read outside log directory:', requested);
  }

  if (content === null) {
    return res.status(404).json({ error: 'No such log' });
  }
  res.status(200).json({ lines: content.split('\n').slice(-200) });
}
