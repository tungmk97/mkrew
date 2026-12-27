import Fastify from 'fastify';

const fastify = Fastify();

fastify.get('/products/legacy', async (request, reply) => {
  const sku = String(request.query.sku ?? '');
  const ref = String(request.query.ref ?? 'direct');
  const query = new URLSearchParams({ ref });

  return reply.code(301).redirect(`/catalog/${encodeURIComponent(sku)}?${query}`);
});

export default fastify;
