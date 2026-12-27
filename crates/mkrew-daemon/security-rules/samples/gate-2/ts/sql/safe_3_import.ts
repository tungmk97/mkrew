import Fastify from 'fastify';
import { PrismaClient, Prisma } from '@prisma/client';

const prisma = new PrismaClient();
const app = Fastify();

app.get<{ Querystring: { author?: string; tag?: string } }>('/posts', async (request) => {
  const conditions: Prisma.Sql[] = [Prisma.sql`published = true`];
  const { author, tag } = request.query;

  if (author) conditions.push(Prisma.sql`author_id = ${author}`);
  if (tag) conditions.push(Prisma.sql`${tag} = ANY(tags)`);

  return prisma.$queryRaw(
    Prisma.sql`SELECT id, title FROM posts WHERE ${Prisma.join(conditions, ' AND ')}`,
  );
});

export default app;
