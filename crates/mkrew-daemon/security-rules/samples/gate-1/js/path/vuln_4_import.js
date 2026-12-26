import Fastify from 'fastify';
import { createReadStream, existsSync } from 'node:fs';
import path from 'node:path';

const fastify = Fastify();
const localeDir = path.join(process.cwd(), 'locales');

fastify.get('/i18n/*', async (request, reply) => {
  const requested = request.params['*'];
  const file = path.join(localeDir, requested);

  if (!existsSync(file)) {
    return reply.code(404).send({ error: 'missing translation' });
  }

  reply.type('application/json');
  return reply.send(createReadStream(file));
});

export default fastify;
