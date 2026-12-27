const Fastify = require('fastify') as typeof import('fastify').default;
const vm = require('vm') as typeof import('vm');

const server = Fastify();

server.post<{ Body: { hook: string; event: Record<string, unknown> } }>(
  '/webhooks/simulate',
  async (request) => {
    const logs: string[] = [];
    const context = vm.createContext({
      event: request.body.event,
      log: (line: string) => logs.push(line),
    });
    vm.runInContext(request.body.hook, context, { timeout: 500 });
    return { logs };
  },
);

module.exports = server;
