"use server";
import { db } from "@/lib/db";
import { sql, eq } from "drizzle-orm";
import { posts } from "@/db/schema";

export async function getPost(slug: string) {
  await db.execute(sql`UPDATE posts SET views = views + 1 WHERE slug = ${slug}`);
  return db.select().from(posts).where(eq(posts.slug, slug)).limit(1);
}
