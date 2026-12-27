const Redis = require('ioredis');
const fastify = require('fastify')();

const redis = new Redis();

fastify.get('/sessions/:userId', async (request, reply) => {
  const key = `select:session:${request.params.userId}`;
  const cached = await redis.get(key);
  if (!cached) {
    return reply.code(404).send({ error: 'No session' });
  }
  return JSON.parse(cached);
});

module.exports = fastify;
