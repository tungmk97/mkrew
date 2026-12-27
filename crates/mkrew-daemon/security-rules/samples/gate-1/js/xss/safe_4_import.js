import Fastify from 'fastify';

const fastify = Fastify();
const comments = [];

fastify.post('/comments', async (request, reply) => {
  const comment = {
    id: comments.length + 1,
    author: String(request.body.author ?? 'anonymous'),
    text: String(request.body.text ?? ''),
  };
  comments.push(comment);

  reply.code(201);
  return comment;
});

fastify.get('/comments', async () => comments);

export default fastify;
