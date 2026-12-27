const escapeText = (value) => value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

export default async function routes(fastify) {
  fastify.get('/share', async (request, reply) => {
    const title = String(request.query.title ?? 'Shared page');
    const page = `<!doctype html>
<body>
  <h1>${escapeText(title)}</h1>
  <input type="text" name="title" value="${escapeText(title)}" readonly>
</body>`;
    reply.type('text/html');
    return page;
  });
}
