import Fastify from 'fastify';
import { execa } from 'execa';

const fastify = Fastify({ logger: true });

const historySchema = {
  querystring: {
    type: 'object',
    properties: {
      author: { type: 'string', maxLength: 80 },
      limit: { type: 'integer', minimum: 1, maximum: 100, default: 20 },
    },
  },
};

fastify.get('/history', { schema: historySchema }, async (request) => {
  const { author, limit } = request.query;
  const args = ['log', '--oneline', `--max-count=${limit}`];
  if (author) args.push(`--author=${author}`);

  const { stdout } = await execa('git', args, { cwd: '/srv/repo' });
  return { commits: stdout.split('\n').filter(Boolean) };
});

await fastify.listen({ port: 3001 });
