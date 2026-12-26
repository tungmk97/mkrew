import { writeFile } from "fs/promises";
import path from "path";
import { randomUUID } from "crypto";

export async function POST(request: Request) {
  const form = await request.formData();
  const file = form.get("file") as File;
  const ext = path.extname(file.name);
  const name = `${randomUUID()}${ext}`;
  await writeFile(path.join("/data/uploads", name), Buffer.from(await file.arrayBuffer()));
  return Response.json({ name });
}
