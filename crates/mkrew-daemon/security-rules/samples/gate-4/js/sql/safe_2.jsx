import { PrismaClient } from '@prisma/client';
import { notFound } from 'next/navigation';

const prisma = new PrismaClient();

export default async function UserPage({ params }) {
  const { id } = await params;
  const [user] = await prisma.$queryRaw`SELECT name, bio FROM "User" WHERE id = ${Number(id) || 0}`;
  if (!user) notFound();

  return (
    <section>
      <h1>{user.name}</h1>
      <p>{user.bio}</p>
    </section>
  );
}
