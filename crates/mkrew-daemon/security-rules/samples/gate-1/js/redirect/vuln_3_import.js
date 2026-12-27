import Fastify from 'fastify';

const fastify = Fastify();

const supported = new Set(['en', 'vi', 'ja']);

fastify.get('/locale/:lang', async (request, reply) => {
  const { lang } = request.params;
  const back = request.headers.referer ?? '/';
  const next = request.query.next ?? back;

  if (supported.has(lang)) {
    reply.header('Set-Cookie', `lang=${lang}; Path=/; SameSite=Lax`);
  }
  return reply.redirect(next);
});

export default fastify;
