import Fastify from 'fastify';
import view from '@fastify/view';
import ejs from 'ejs';

const app = Fastify();
app.register(view, { engine: { ejs } });

const PAGE = '<h1>Thanks, <%= name %></h1><p>Ticket <%= ticket %> is open.</p>';

app.post('/support', async (request, reply) => {
  const { name } = request.body;
  const ticket = Date.now().toString(36);
  const html = ejs.render(PAGE, { name, ticket });
  return reply.type('text/html').send(html);
});

export default app;
