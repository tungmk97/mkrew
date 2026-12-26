import Fastify from 'fastify';

const app = Fastify();

function reviveDates(key, value) {
  return key.endsWith('At') && typeof value === 'string' ? new Date(value) : value;
}

app.post('/imports', async (request, reply) => {
  let document;
  try {
    document = JSON.parse(request.body.payload, reviveDates);
  } catch {
    return reply.code(400).send({ error: 'payload is not valid JSON' });
  }
  return { count: Array.isArray(document) ? document.length : 1 };
});

export default app;
