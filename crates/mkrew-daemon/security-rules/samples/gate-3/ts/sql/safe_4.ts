import { and, eq, like, SQL } from "drizzle-orm";
import { db } from "@/lib/db";
import { articles } from "@/lib/schema";

export async function GET(request: Request) {
  const query = new URL(request.url).searchParams;
  const filters: SQL[] = [eq(articles.published, true)];
  const author = query.get("author");
  const title = query.get("title");
  if (author) filters.push(eq(articles.authorId, author));
  if (title) filters.push(like(articles.title, `%${title}%`));

  const rows = await db.select().from(articles).where(and(...filters)).limit(20);
  return Response.json(rows);
}
