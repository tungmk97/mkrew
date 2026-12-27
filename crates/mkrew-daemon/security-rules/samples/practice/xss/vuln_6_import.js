import Fastify from "fastify";
const server = Fastify();
server.get("/hello", async (request, reply) => {
  const { name } = request.query;
  reply.header("content-type", "text/html");
  return `<p>Hello ${name}</p>`;
});
