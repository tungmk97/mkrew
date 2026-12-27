import { desc } from "drizzle-orm";
import { db } from "@/db";
import { players } from "@/db/schema";

const SORTABLE = {
  score: players.score,
  wins: players.wins,
  joined: players.createdAt,
} as const;

export default async function LeaderboardPage({
  searchParams,
}: {
  searchParams: Promise<{ sort?: string }>;
}) {
  const { sort } = await searchParams;
  const column = sort === "wins" || sort === "joined" ? SORTABLE[sort] : SORTABLE.score;
  const rows = await db.select().from(players).orderBy(desc(column)).limit(20);

  return (
    <ol>
      {rows.map((player) => (
        <li key={player.id}>{player.name}</li>
      ))}
    </ol>
  );
}
