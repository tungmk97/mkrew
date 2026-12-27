"use server";
export async function save(formData: FormData) {
  const row = await db.insert(t).values({ n: String(formData.get("n")) }).returning();
  redirect(`/items/${row[0].id}`);
}
