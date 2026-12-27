import Fastify from "fastify";
import { createWriteStream } from "node:fs";
import path from "node:path";
import { pipeline } from "node:stream/promises";
import multipart from "@fastify/multipart";

const app = Fastify();
app.register(multipart);

const IMPORT_DIR = path.resolve("var/imports");

app.post("/imports", async (request, reply) => {
  const upload = await request.file();
  if (!upload) return reply.code(400).send({ error: "no file" });

  const safeName = path.basename(upload.filename).replace(/[^\w.-]/g, "_");
  const target = path.join(IMPORT_DIR, `${Date.now()}-${safeName}`);
  await pipeline(upload.file, createWriteStream(target));
  return { stored: path.basename(target) };
});
