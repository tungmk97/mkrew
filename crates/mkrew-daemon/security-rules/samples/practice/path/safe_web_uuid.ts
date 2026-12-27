export async function POST(request: Request) {
  const form = await request.formData();
  const file = form.get("file") as File;
  await writeFile(path.join("uploads", `${randomUUID()}.bin`), Buffer.from(await file.arrayBuffer()));
  return Response.json({});
}
