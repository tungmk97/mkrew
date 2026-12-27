import { readFile } from 'node:fs/promises';
import path from 'node:path';

const CHANGELOG = path.join(process.cwd(), 'data', 'changelog.json');

export default async function handler(req, res) {
  const since = String(req.query.since ?? '');
  const entries = JSON.parse(await readFile(CHANGELOG, 'utf8'));
  const recent = entries.filter((entry) => entry.date >= since);
  res.status(200).json({ entries: recent });
}
