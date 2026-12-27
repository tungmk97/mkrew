import { PrismaClient } from '@prisma/client';

const prisma = new PrismaClient();

export default async function handler(req, res) {
  const term = `%${req.query.q ?? ''}%`;
  const articles = await prisma.$queryRaw`
    SELECT id, title, published_at
    FROM articles
    WHERE title ILIKE ${term}
    ORDER BY published_at DESC
    LIMIT 25
  `;
  res.status(200).json(articles);
}
