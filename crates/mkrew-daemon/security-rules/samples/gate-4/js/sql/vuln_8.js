export default async function routes(fastify) {
  fastify.get('/articles/tag/:tag', async (request) => {
    const { tag } = request.params;
    const limit = Number.parseInt(request.query.limit, 10) || 10;
    const client = await fastify.pg.connect();
    try {
      const text = `SELECT id, title FROM articles WHERE '${tag}' = ANY(tags) LIMIT $1`;
      const { rows } = await client.query(text, [limit]);
      return rows;
    } finally {
      client.release();
    }
  });
}
