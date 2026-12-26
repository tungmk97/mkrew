import Fastify from 'fastify';

const app = Fastify();

app.post('/integrations/verify', async (request, reply) => {
  const { callbackUrl, secret } = request.body;
  const response = await fetch(callbackUrl, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ challenge: secret }),
  });
  if (!response.ok) {
    return reply.code(424).send({ status: response.status });
  }
  return { verified: true };
});

export default app;
