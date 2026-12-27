import Fastify from 'fastify';
import knex from 'knex';

const fastify = Fastify();
const db = knex({ client: 'pg', connection: process.env.DATABASE_URL });

fastify.get('/metrics/:team', async (request) => {
  const { team } = request.params;
  const since = request.query.since ?? '2026-01-01';

  const { rows } = await db.raw(
    `select day, sum(points) as points
       from activity
      where team_slug = ? and day >= '${since}'
      group by day`,
    [team],
  );
  return rows;
});

export default fastify;
