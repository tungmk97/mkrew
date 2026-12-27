import Fastify from 'fastify';
import * as formatters from './formatters.js';

const fastify = Fastify();

const schema = {
  body: {
    type: 'object',
    required: ['format', 'records'],
    properties: {
      format: { type: 'string', enum: ['csv', 'tsv', 'markdown'] },
      records: { type: 'array', items: { type: 'object' } },
    },
  },
};

fastify.post('/export', { schema }, async (request) => {
  const { format, records } = request.body;
  const render = formatters[format];
  return { document: render(records) };
});

export default fastify;
