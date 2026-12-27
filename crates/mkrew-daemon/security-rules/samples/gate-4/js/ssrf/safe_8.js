import { request as httpRequest } from 'undici';

const BACKENDS = new Map([
  ['billing', 'http://billing.internal:8080'],
  ['catalog', 'http://catalog.internal:8080'],
]);

export default async function routes(fastify) {
  fastify.get('/proxy/:service/health', async (request, reply) => {
    const origin = BACKENDS.get(request.params.service);
    if (!origin) {
      return reply.code(404).send({ error: 'unknown service' });
    }
    const { statusCode } = await httpRequest(`${origin}/health`);
    return { statusCode };
  });
}
