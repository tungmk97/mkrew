import { data } from 'react-router';
import { readFile } from 'node:fs/promises';
import { resolve, relative, isAbsolute } from 'node:path';

const THEMES = resolve('themes');

function insideThemes(candidate) {
  const rel = relative(THEMES, candidate);
  return rel !== '' && !rel.startsWith('..') && !isAbsolute(rel);
}

export async function loader({ request }) {
  const theme = new URL(request.url).searchParams.get('theme') ?? 'light.json';
  const file = resolve(THEMES, theme);
  if (!insideThemes(file)) {
    throw data('Bad theme', { status: 400 });
  }
  return data({ theme: JSON.parse(await readFile(file, 'utf8')) });
}
