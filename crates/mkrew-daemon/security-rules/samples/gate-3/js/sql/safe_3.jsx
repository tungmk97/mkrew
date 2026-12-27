import { sql } from '@/lib/postgres';

const SORT_COLUMNS = new Map([
  ['date', 'created_at'],
  ['total', 'total'],
]);

export default async function OrdersPage({ params, searchParams }) {
  const { customerId } = await params;
  const { sort } = await searchParams;
  const column = SORT_COLUMNS.get(sort) ?? 'created_at';

  const orders = await sql.query(
    `SELECT id, total FROM orders WHERE customer_id = $1 ORDER BY ${column} DESC`,
    [customerId],
  );

  return (
    <ul>
      {orders.rows.map((order) => (
        <li key={order.id}>{order.total}</li>
      ))}
    </ul>
  );
}
