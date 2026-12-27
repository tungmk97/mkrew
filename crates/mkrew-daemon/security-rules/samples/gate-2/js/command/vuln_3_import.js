import Fastify from 'fastify';
import { spawn } from 'node:child_process';

const fastify = Fastify({ logger: true });

fastify.post('/thumbnails', (request, reply) => {
  const { source, width = 320 } = request.body;
  const child = spawn(`convert uploads/${source} -resize ${Number(width)} out/thumb.png`, {
    shell: true,
  });

  child.on('close', (code) => {
    reply.code(code === 0 ? 200 : 500).send({ done: code === 0 });
  });
});

await fastify.listen({ port: 3000 });
