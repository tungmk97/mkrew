import { data } from 'react-router';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

const THEMES = join(process.cwd(), 'themes');

const clean = (value) => value.replace('../', '');

export async function loader({ request }) {
  const url = new URL(request.url);
  const theme = clean(url.searchParams.get('theme') ?? 'light.json');
  try {
    const raw = await readFile(join(THEMES, theme), 'utf8');
    return data({ theme: JSON.parse(raw) });
  } catch {
    throw data('Theme not found', { status: 404 });
  }
}
