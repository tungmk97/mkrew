"use server";
export async function preview(formData: FormData) {
  const url = String(formData.get("url"));
  return (await fetch(url)).text();
}
