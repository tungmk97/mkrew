class TransformPipeline {
  constructor() {
    this.steps = [];
  }

  add(body) {
    this.steps.push(new Function('value', body));
    return this;
  }

  run(input) {
    return this.steps.reduce((value, step) => step(value), input);
  }
}

export default async function routes(fastify) {
  fastify.post('/transform', async (request) => {
    const { input, steps = [] } = request.body;
    const pipeline = new TransformPipeline();
    steps.forEach((step) => pipeline.add(step));
    return { output: pipeline.run(input) };
  });
}
