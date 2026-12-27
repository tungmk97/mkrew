const LOCALES = ['en', 'vi', 'ja'];

export default async function routes(fastify) {
  fastify.get('/locale/:lang', async (request, reply) => {
    const { lang } = request.params;
    if (!LOCALES.includes(lang)) {
      return reply.code(404).send({ error: 'unknown locale' });
    }
    reply.setCookie('lang', lang, { path: '/' });
    const back = request.query.back ?? '/';
    return reply.redirect(back);
  });
}
