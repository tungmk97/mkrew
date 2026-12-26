import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { z } from "zod";

const Note = z.object({
  notebook: z.string().min(1),
  id: z.string().uuid(),
  body: z.string().max(20_000),
});

export async function PUT(request: Request) {
  const note = Note.parse(await request.json());
  const dir = path.join("/srv/notes", note.notebook);
  await mkdir(dir, { recursive: true });
  await writeFile(path.join(dir, `${note.id}.md`), note.body, "utf8");
  return Response.json({ saved: true });
}
