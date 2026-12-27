import Fastify from 'fastify';
import spawn from 'cross-spawn';

const app = Fastify();

const schema = {
  body: {
    type: 'object',
    required: ['message'],
    properties: { message: { type: 'string', maxLength: 200 } },
  },
};

app.post<{ Body: { message: string } }>('/notify', { schema }, async (request, reply) => {
  const child = spawn('notify-send', ['--app-name=deploy', '--', request.body.message], {
    stdio: 'ignore',
  });
  child.unref();
  return reply.code(202).send({ queued: true });
});

export default app;
