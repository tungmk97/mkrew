const knex = require('knex');

interface Ctx {
  query: { city?: string; min?: string };
  body?: unknown;
}

const db = knex({ client: 'mysql2', connection: process.env.DATABASE_URL });

async function listVenues(ctx: Ctx): Promise<void> {
  const city = String(ctx.query.city ?? '');
  const capacity = Number(ctx.query.min) || 0;

  ctx.body = await db('venues')
    .select('id', 'name', 'capacity')
    .where({ city })
    .andWhere('capacity', '>=', capacity)
    .orderBy('name');
}

module.exports = { listVenues };
