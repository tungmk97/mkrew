import Fastify from 'fastify';
import knex from 'knex';

const db = knex({ client: 'pg', connection: process.env.PG_URL });
const app = Fastify();

app.get('/employees', async (request) => {
  const { department, orderBy = 'last_name' } = request.query;
  return db('employees')
    .select('id', 'first_name', 'last_name')
    .where({ department })
    .orderByRaw(`${orderBy} ASC`)
    .limit(50);
});

export default app;
