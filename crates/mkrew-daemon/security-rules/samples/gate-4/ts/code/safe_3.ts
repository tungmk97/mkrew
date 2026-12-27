import { NextResponse } from "next/server";
import { z } from "zod";

const layoutSchema = z.object({
  columns: z.number().int().min(1).max(12),
  widgets: z.array(z.string()).max(30),
});

export async function POST(request: Request) {
  const form = await request.formData();
  let decoded: unknown;
  try {
    decoded = JSON.parse(String(form.get("layout")));
  } catch {
    return NextResponse.json({ error: "layout is not JSON" }, { status: 400 });
  }
  const layout = layoutSchema.safeParse(decoded);
  if (!layout.success) {
    return NextResponse.json({ error: "unexpected shape" }, { status: 422 });
  }
  return NextResponse.json(layout.data);
}
