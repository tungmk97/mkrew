const Fastify = require('fastify') as typeof import('fastify').default;
const { execFile } = require('child_process') as typeof import('child_process');

const server = Fastify();

type LogQuery = { Querystring: { term: string; file?: string } };

function searchLogs(term: string): Promise<string> {
  const pipeline = `grep -i "${term}" /var/log/app/current.log | tail -n 100`;
  return new Promise((resolve) => {
    execFile('/bin/sh', ['-c', pipeline], (_err, stdout) => resolve(stdout));
  });
}

server.get<LogQuery>('/logs/search', async (request) => {
  const matches = await searchLogs(request.query.term);
  return { lines: matches.split('\n').filter(Boolean) };
});

module.exports = server;
