import Fastify from 'fastify';
import axios from 'axios';

const app = Fastify();

const PARTNERS = ['hooks.slack.com', 'discord.com'];

app.post<{ Body: { webhook: string; text: string } }>('/announce', async (request, reply) => {
  const hook = new URL(request.body.webhook);
  if (hook.protocol !== 'https:' || !PARTNERS.includes(hook.hostname)) {
    return reply.code(400).send({ error: 'unsupported webhook' });
  }
  await axios.post(
    hook.href,
    { text: request.body.text },
    { maxRedirects: 0, timeout: 3000 },
  );
  return { delivered: true };
});

export default app;
