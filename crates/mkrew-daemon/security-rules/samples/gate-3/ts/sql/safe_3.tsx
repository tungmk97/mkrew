import { desc } from "drizzle-orm";
import { db } from "@/lib/db";
import { players } from "@/lib/schema";

const COLUMNS = new Map([
  ["score", players.score],
  ["joined", players.createdAt],
]);

export default async function LeaderboardPage({ searchParams }: { searchParams: Promise<{ sort?: string }> }) {
  const { sort = "score" } = await searchParams;
  const column = COLUMNS.get(sort) ?? players.score;
  const rows = await db.select().from(players).orderBy(desc(column)).limit(25);

  return (
    <ol>
      {rows.map((row) => (
        <li key={row.id}>{row.handle}: {row.score}</li>
      ))}
    </ol>
  );
}
