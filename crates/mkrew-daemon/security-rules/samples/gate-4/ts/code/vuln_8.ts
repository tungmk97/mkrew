import Fastify from "fastify";
import pug from "pug";

const app = Fastify();

app.get<{ Querystring: { title?: string } }>("/card", async (request, reply) => {
  const title = request.query.title ?? "Untitled";
  if (title.length > 200) {
    return reply.code(413).send({ error: "title too long" });
  }
  const markup = pug.render(`div.card\n  h3 ${title}`);
  return reply.type("text/plain").send(markup);
});
