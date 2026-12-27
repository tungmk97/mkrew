import Fastify from 'fastify';
import got from 'got';

const fastify = Fastify();
const catalogApi = got.extend({
  prefixUrl: 'http://catalog.internal:8080',
  followRedirect: false,
});

const schema = {
  params: {
    type: 'object',
    properties: { itemId: { type: 'string', pattern: '^[A-Z]{3}-[0-9]{6}$' } },
  },
};

fastify.get('/items/:itemId', { schema }, async (request) => {
  const item = await catalogApi(`items/${request.params.itemId}`).json();
  return { name: item.name, price: item.price };
});

export default fastify;
