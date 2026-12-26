const Fastify = require('fastify');

const app = Fastify();
const SITE = 'https://app.example.com';

function localTarget(value) {
  const url = new URL(value || '/', SITE);
  return url.origin === SITE ? url.href : `${SITE}/`;
}

app.post('/logout', async (request, reply) => {
  await request.session?.destroy();
  return reply.redirect(localTarget(request.query.returnTo));
});

module.exports = app;
