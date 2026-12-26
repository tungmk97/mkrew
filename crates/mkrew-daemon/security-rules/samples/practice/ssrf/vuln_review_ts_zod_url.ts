"use server";
import { z } from "zod";
const schema = z.object({ url: z.string().url(), name: z.string().min(1) });

export async function addFeed(_prev: unknown, formData: FormData) {
  const parsed = schema.safeParse(Object.fromEntries(formData));
  if (!parsed.success) return { error: "Invalid" };
  const res = await fetch(parsed.data.url);
  return { items: (await res.text()).length };
}
