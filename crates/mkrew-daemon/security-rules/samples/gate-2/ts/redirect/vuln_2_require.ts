const Fastify = require('fastify') as typeof import('fastify').default;

const app = Fastify();
const LOCALES = new Set(['en', 'de', 'vi']);

app.get<{ Querystring: { lang: string; back?: string } }>('/language', async (request, reply) => {
  const { lang, back } = request.query;
  if (LOCALES.has(lang)) {
    reply.header('set-cookie', `lang=${lang}; Path=/; SameSite=Lax`);
  }
  const previous = back ?? request.headers.referer ?? '/';
  return reply.code(303).header('location', previous).send();
});

module.exports = app;
