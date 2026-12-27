import { Router } from 'express';
import { readFile } from 'node:fs/promises';
import path from 'node:path';

export const themes = Router();

const BASE = path.resolve('themes');

function resolveTheme(name: string): string | null {
  const full = path.resolve(BASE, name, 'theme.json');
  const relative = path.relative(BASE, full);
  return relative.startsWith('..') || path.isAbsolute(relative) ? null : full;
}

themes.get('/themes/:name', async (req, res) => {
  const file = resolveTheme(req.params.name);
  if (!file) {
    return res.status(400).json({ error: 'invalid theme' });
  }
  res.json(JSON.parse(await readFile(file, 'utf8')));
});
