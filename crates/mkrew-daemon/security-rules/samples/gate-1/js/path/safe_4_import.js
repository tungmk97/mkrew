import Fastify from 'fastify';
import { readFile } from 'node:fs/promises';

const fastify = Fastify();

const DOCUMENTS = new Map([
  ['terms', new URL('./legal/terms.md', import.meta.url)],
  ['privacy', new URL('./legal/privacy.md', import.meta.url)],
  ['cookies', new URL('./legal/cookies.md', import.meta.url)],
]);

fastify.get('/legal/:slug', async (request, reply) => {
  const location = DOCUMENTS.get(request.params.slug);
  if (!location) {
    return reply.code(404).send({ error: 'unknown document' });
  }

  return { markdown: await readFile(location, 'utf8') };
});

export default fastify;
