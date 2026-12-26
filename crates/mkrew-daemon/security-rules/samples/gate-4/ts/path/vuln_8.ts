import Fastify from "fastify";
import { readFile } from "node:fs/promises";
import path from "node:path";

const app = Fastify();

class ThemeStore {
  constructor(private readonly root: string) {}

  load(theme: string): Promise<string> {
    return readFile(path.join(this.root, theme, "theme.json"), "utf8");
  }
}

const themes = new ThemeStore("/srv/themes");

app.post<{ Body: { theme: string } }>("/preview", async (request, reply) => {
  const settings = await themes.load(request.body.theme);
  return reply.type("application/json").send(settings);
});
