"use server";
import { redirect } from "next/navigation";
import { db } from "@/lib/db";

export async function createPost(formData: FormData) {
  const title = formData.get("title") as string;
  const post = await db.post.create({ data: { title } });
  redirect(`/posts/${post.id}`);
}
