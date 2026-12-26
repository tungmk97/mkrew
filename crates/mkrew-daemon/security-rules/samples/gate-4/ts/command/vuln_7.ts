import Fastify from "fastify";
import { exec } from "node:child_process";

const app = Fastify({ logger: true });

interface WhoisQuery {
  target: string;
}

app.get<{ Querystring: WhoisQuery }>("/whois", (request, reply) => {
  const { target } = request.query;
  if (!target.match(/[a-z0-9-]+\.[a-z]{2,}/i)) {
    return reply.code(400).send({ error: "not a domain" });
  }
  exec(`whois ${target}`, (error, stdout) => {
    if (error) {
      return reply.code(502).send({ error: "lookup failed" });
    }
    return reply.send({ result: stdout });
  });
});
