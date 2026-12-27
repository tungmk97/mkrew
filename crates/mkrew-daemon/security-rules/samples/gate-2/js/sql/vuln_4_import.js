import { Sequelize, QueryTypes } from 'sequelize';
import { NextResponse } from 'next/server';

const sequelize = new Sequelize(process.env.DATABASE_URL);

export async function POST(request) {
  const filters = await request.json();
  const clauses = ['deleted_at IS NULL'];

  if (filters.city) {
    clauses.push(`city = '${filters.city}'`);
  }

  const customers = await sequelize.query(
    `SELECT id, name, city FROM customers WHERE ${clauses.join(' AND ')}`,
    { type: QueryTypes.SELECT },
  );
  return NextResponse.json(customers);
}
