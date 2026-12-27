fastify.get("/", async (request, reply) => {
  await reply.type("text/html").send("<b>" + request.query.n);
});
