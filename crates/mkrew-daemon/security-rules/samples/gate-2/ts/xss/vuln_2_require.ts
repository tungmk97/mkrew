const Fastify = require('fastify') as typeof import('fastify').default;

const server = Fastify();

interface ErrorQuery {
  code?: string;
  detail?: string;
}

server.get<{ Querystring: ErrorQuery }>('/error', async (request, reply) => {
  const { code = '500', detail = 'Something went wrong' } = request.query;
  const rows = [`<dt>Status</dt><dd>${Number(code)}</dd>`, `<dt>Detail</dt><dd>${detail}</dd>`];
  reply.header('content-type', 'text/html; charset=utf-8');
  return `<dl>${rows.join('')}</dl>`;
});

module.exports = server;
