import sanitizeHtml from 'sanitize-html';

export default async function routes(fastify) {
  fastify.get('/share', async (request, reply) => {
    const title = sanitizeHtml(String(request.query.title ?? 'Shared page'), {
      allowedTags: [],
      allowedAttributes: {},
    });
    reply.type('text/html');
    return `<!doctype html><body><h1>${title}</h1></body>`;
  });
}
