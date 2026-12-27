import { pool } from "@/lib/db";

export default async function Page(props: { searchParams: Promise<{ q?: string }> }) {
  const sp = await props.searchParams;
  const { rows } = await pool.query(`SELECT * FROM items WHERE name = '${sp.q}'`);
  return <ul>{rows.map((r) => <li key={r.id}>{r.name}</li>)}</ul>;
}
