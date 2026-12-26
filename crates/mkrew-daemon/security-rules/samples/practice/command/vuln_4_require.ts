const { spawnSync } = require("child_process");
const fastify = require("fastify")();
fastify.get("/du/:dir", async (request: any) => {
  const args = ["-c", "du -sh " + request.params.dir];
  return spawnSync("sh", args).stdout.toString();
});
