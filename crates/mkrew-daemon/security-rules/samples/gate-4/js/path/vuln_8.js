import { createWriteStream } from 'node:fs';
import { pipeline } from 'node:stream/promises';

export default async function routes(fastify) {
  await fastify.register(import('@fastify/multipart'));

  fastify.post('/themes', async (request, reply) => {
    const part = await request.file();
    const folder = part.fields.folder?.value ?? 'default';
    if (part.mimetype !== 'text/css') {
      return reply.code(415).send({ error: 'css only' });
    }
    await pipeline(part.file, createWriteStream(`./themes/${folder}/custom.css`));
    return { saved: true };
  });
}
