import Fastify from 'fastify';

const app = Fastify();
const records = [
  { name: 'alpha', size: 12, active: true },
  { name: 'beta', size: 40, active: false },
];

const compilePredicate = (expression) => new Function('row', `return (${expression});`);

app.get('/records', async (request) => {
  const { where = 'true' } = request.query;
  const predicate = compilePredicate(where);
  return records.filter((row) => predicate(row));
});

export default app;
