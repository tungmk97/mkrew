const Fastify = require('fastify');
const fs = require('fs');
const path = require('path');

const fastify = Fastify();
const EXPORT_DIR = path.resolve(__dirname, 'exports');

fastify.get('/exports/*', async (request, reply) => {
  const requested = path.resolve(EXPORT_DIR, request.params['*']);
  if (!requested.startsWith(EXPORT_DIR + path.sep)) {
    return reply.code(403).send({ error: 'forbidden' });
  }
  reply.type('application/octet-stream');
  return reply.send(fs.createReadStream(requested));
});

module.exports = fastify;
