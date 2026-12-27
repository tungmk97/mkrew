import { sql } from "drizzle-orm";
import { db } from "@/db";

type Props = {
  searchParams: Promise<{ sort?: string }>;
};

export default async function LeaderboardPage({ searchParams }: Props) {
  const { sort = "score" } = await searchParams;
  const result = await db.execute<{ id: number; name: string; score: number }>(
    sql`SELECT id, name, score FROM players ORDER BY ${sql.raw(sort)} DESC LIMIT 20`,
  );

  return (
    <ol>
      {result.rows.map((player) => (
        <li key={player.id}>{player.name}: {player.score}</li>
      ))}
    </ol>
  );
}
