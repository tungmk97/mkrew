"use server";
export async function preview(url: string) {
  const r = await fetch(url);
  return r.text();
}
