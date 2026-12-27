import Fastify from "fastify";
import got from "got";

const app = Fastify({ logger: true });

app.post<{ Body: { callback: string; jobId: string } }>("/jobs/notify", async (request) => {
  const { callback, jobId } = request.body;
  const protocol = new URL(callback).protocol;
  if (protocol !== "http:" && protocol !== "https:") {
    request.log.warn({ protocol }, "unexpected callback protocol");
  }
  await got.post(callback, { json: { jobId, state: "complete" } });
  return { delivered: true };
});
