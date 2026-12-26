import express from 'express';
import { PrismaClient } from '@prisma/client';

const app = express();
const prisma = new PrismaClient();

app.get('/authors/:handle/posts', async (req, res, next) => {
  const { handle } = req.params;
  try {
    const posts = await prisma.$queryRaw`
      SELECT p.id, p.title
        FROM "Post" p
        JOIN "User" u ON u.id = p."authorId"
       WHERE u.handle = ${handle}
       ORDER BY p."createdAt" DESC`;
    res.json(posts);
  } catch (err) {
    next(err);
  }
});

export default app;
