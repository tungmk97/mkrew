import Fastify from 'fastify';
import { execaCommand } from 'execa';

const fastify = Fastify({ logger: true });

const lookupSchema = {
  querystring: {
    type: 'object',
    required: ['domain'],
    properties: { domain: { type: 'string' } },
  },
};

fastify.get('/dns', { schema: lookupSchema }, async (request) => {
  const { domain } = request.query;
  const { stdout } = await execaCommand(`dig +short ${domain}`, {
    shell: true,
  });
  return { records: stdout.split('\n').filter(Boolean) };
});

await fastify.listen({ port: 3000 });
