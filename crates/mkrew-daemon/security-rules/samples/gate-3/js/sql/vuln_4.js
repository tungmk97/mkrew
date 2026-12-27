import { prisma } from '../../lib/prisma';

export default async function handler(req, res) {
  if (req.method !== 'GET') {
    return res.status(405).end();
  }
  const { status = 'open' } = req.query;
  const query = `SELECT id, subject FROM "Ticket" WHERE status = '${status}' ORDER BY id`;
  const tickets = await prisma.$queryRawUnsafe(query);
  res.status(200).json({ tickets });
}
