import Fastify from 'fastify';
import { create, all } from 'mathjs';

const math = create(all);
const app = Fastify();

const FORMULAS = {
  bmi: math.compile('weight / (height ^ 2)'),
  density: math.compile('mass / volume'),
} as const;

app.post<{ Body: { formula: string; scope: Record<string, number> } }>(
  '/formulas',
  async (request, reply) => {
    const { formula, scope } = request.body;
    if (formula !== 'bmi' && formula !== 'density') {
      return reply.code(404).send({ error: 'unknown formula' });
    }
    const numbers = Object.fromEntries(Object.entries(scope).map(([k, v]) => [k, Number(v)]));
    return { result: FORMULAS[formula].evaluate(numbers) };
  },
);

export default app;
