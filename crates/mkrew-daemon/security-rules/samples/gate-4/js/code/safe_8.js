const TRANSFORMS = new Map([
  ['upper', (value) => value.toUpperCase()],
  ['trim', (value) => value.trim()],
  ['reverse', (value) => [...value].reverse().join('')],
]);

export default async function routes(fastify) {
  fastify.post('/transform', async (request, reply) => {
    const { input, steps = [] } = request.body;
    const functions = steps.map((name) => TRANSFORMS.get(name));
    if (functions.some((fn) => !fn)) {
      return reply.code(400).send({ error: 'unknown step' });
    }
    return { output: functions.reduce((value, fn) => fn(value), String(input)) };
  });
}
