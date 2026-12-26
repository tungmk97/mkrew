import { createWriteStream } from 'node:fs';
import { pipeline } from 'node:stream/promises';
import path from 'node:path';

const THEMES = new Set(['default', 'dark', 'contrast']);

export default async function routes(fastify) {
  await fastify.register(import('@fastify/multipart'));

  fastify.post('/themes/:theme', async (request, reply) => {
    const { theme } = request.params;
    if (!THEMES.has(theme)) {
      return reply.code(404).send({ error: 'unknown theme' });
    }
    const part = await request.file();
    await pipeline(part.file, createWriteStream(path.join('themes', theme, 'custom.css')));
    return { saved: true };
  });
}
