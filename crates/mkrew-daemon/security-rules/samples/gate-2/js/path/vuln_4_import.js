import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

const LOCALE_DIR = join(process.cwd(), 'locales');

async function loadMessages(locale) {
  const raw = await readFile(join(LOCALE_DIR, locale, 'messages.json'), 'utf8');
  return JSON.parse(raw);
}

export default async function handler(req, res) {
  const locale = req.cookies.locale || req.query.locale || 'en';
  try {
    res.status(200).json(await loadMessages(locale));
  } catch {
    res.status(404).json({ error: 'locale not available' });
  }
}
