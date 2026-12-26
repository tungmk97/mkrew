const LOCALES = ['en', 'vi', 'ja'];
const ONE_YEAR = 60 * 60 * 24 * 365;

export default async function routes(fastify) {
  fastify.get('/locale/:lang', async (request, reply) => {
    const lang = LOCALES.find((code) => code === request.params.lang) ?? 'en';
    reply.setCookie('lang', lang, { path: '/', maxAge: ONE_YEAR });
    return reply.redirect(`/${lang}/home`);
  });
}
