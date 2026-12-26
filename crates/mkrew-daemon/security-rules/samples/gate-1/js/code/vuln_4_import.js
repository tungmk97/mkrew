import Fastify from 'fastify';
import { runInNewContext } from 'node:vm';

const fastify = Fastify();

class Workflow {
  constructor(steps) {
    this.steps = steps;
  }

  run(input) {
    return this.steps.reduce((value, step) => runInNewContext(step, { value }), input);
  }
}

fastify.post('/workflows/preview', async (request) => {
  const { steps, input } = request.body;
  const workflow = new Workflow(steps);
  return { output: workflow.run(input) };
});

export default fastify;
