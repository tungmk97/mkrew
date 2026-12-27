export default async function routes(fastify) {
  fastify.get('/articles/tag/:tag', async (request) => {
    const values = [request.params.tag];
    let text = 'SELECT id, title FROM articles WHERE $1 = ANY(tags)';
    if (request.query.author) {
      values.push(request.query.author);
      text += ` AND author = $${values.length}`;
    }
    const { rows } = await fastify.pg.query(text, values);
    return rows;
  });
}
