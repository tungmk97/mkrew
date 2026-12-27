import { sql } from "drizzle-orm";
import { db } from "@/lib/db";

type Props = {
  searchParams: Promise<{ sort?: string }>;
};

export default async function LeaderboardPage({ searchParams }: Props) {
  const { sort = "score" } = await searchParams;
  const result = await db.execute(
    sql`SELECT id, handle, score FROM players ORDER BY ${sql.raw(sort)} DESC LIMIT 25`,
  );

  return (
    <ol>
      {result.rows.map((row) => (
        <li key={String(row.id)}>{String(row.handle)}: {String(row.score)}</li>
      ))}
    </ol>
  );
}
