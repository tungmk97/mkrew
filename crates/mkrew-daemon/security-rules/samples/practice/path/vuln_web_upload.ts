import { writeFile } from "fs/promises";
import path from "path";
export async function POST(request: Request) {
  const form = await request.formData();
  const file = form.get("file") as File;
  const buf = Buffer.from(await file.arrayBuffer());
  await writeFile(path.join("uploads", file.name), buf);
  return Response.json({});
}
