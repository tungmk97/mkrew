const fastify = require('fastify')();

fastify.get('/connect/calendar', async (request, reply) => {
  const authorize = new URL('https://accounts.google.com/o/oauth2/v2/auth');
  authorize.search = new URLSearchParams({
    client_id: process.env.GOOGLE_CLIENT_ID,
    redirect_uri: 'https://app.acme.com/oauth/google',
    response_type: 'code',
    scope: 'https://www.googleapis.com/auth/calendar.readonly',
    state: String(request.query.workspace ?? ''),
  }).toString();

  return reply.redirect(authorize.href);
});

module.exports = fastify;
