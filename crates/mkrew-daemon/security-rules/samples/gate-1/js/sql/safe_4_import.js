import Fastify from 'fastify';
import pg from 'pg';

const fastify = Fastify();
const db = new pg.Pool();

fastify.post('/inventory/lookup', async (request, reply) => {
  const skus = Array.isArray(request.body?.skus) ? request.body.skus.map(String) : [];
  if (skus.length === 0) {
    return reply.code(400).send({ error: 'skus required' });
  }

  const placeholders = skus.map((_, i) => `$${i + 1}`).join(', ');
  const { rows } = await db.query(
    `SELECT sku, on_hand FROM inventory WHERE sku IN (${placeholders})`,
    skus,
  );
  return rows;
});

export default fastify;
