import Fastify from 'fastify';
import got from 'got';

const fastify = Fastify();

fastify.get('/status/:region', async (request, reply) => {
  const { region } = request.params;
  const endpoint = `https://${region}.status.example.com/v1/health`;

  try {
    const health = await got(endpoint, { timeout: { request: 3000 } }).json();
    return { region, health };
  } catch {
    return reply.code(502).send({ error: 'region unreachable' });
  }
});

export default fastify;
