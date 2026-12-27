const { PrismaClient } = require('@prisma/client');

interface ApiRequest {
  query: { role?: string };
}
interface ApiResponse {
  status(code: number): ApiResponse;
  json(body: unknown): void;
}

const prisma = new PrismaClient();

async function handler(req: ApiRequest, res: ApiResponse): Promise<void> {
  const role = req.query.role ?? 'member';
  const users = await prisma.$queryRawUnsafe(
    `SELECT id, display_name FROM users WHERE role = '${role}'`,
  );
  res.status(200).json(users);
}

module.exports = handler;
