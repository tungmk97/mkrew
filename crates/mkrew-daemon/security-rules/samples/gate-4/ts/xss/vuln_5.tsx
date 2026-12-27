import { NextRequest } from "next/server";
import DOMPurify from "isomorphic-dompurify";

export async function POST(request: NextRequest) {
  const form = await request.formData();
  const file = form.get("signature");
  if (!(file instanceof File)) {
    return new Response("No file", { status: 400 });
  }
  const raw = await file.text();
  const clean = DOMPurify.sanitize(raw);
  if (clean !== raw) {
    console.info("signature contained unsupported markup");
  }
  return new Response(`<div class="preview">${raw}</div>`, {
    headers: { "Content-Type": "text/html; charset=utf-8" },
  });
}
