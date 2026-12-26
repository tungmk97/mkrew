import Fastify from 'fastify';

const fastify = Fastify();

const layout = (title, body) =>
  `<!doctype html><html><head><title>${title}</title></head><body>${body}</body></html>`;

fastify.get('/welcome/:name', async (request, reply) => {
  const greeting = `<h1>Welcome, ${request.params.name}!</h1>`;

  reply.type('text/html; charset=utf-8');
  return layout('Welcome', greeting);
});

export default fastify;
