import { PrismaClient } from "@prisma/client";

type Command = { name: string; exec: (userId: string) => Promise<unknown> };

const prisma = new PrismaClient();

const commands: Command[] = [
  { name: "archive", exec: (userId) => prisma.task.updateMany({ where: { userId, done: true }, data: { archived: true } }) },
  { name: "purge", exec: (userId) => prisma.task.deleteMany({ where: { userId, archived: true } }) },
];

export async function POST(req: Request): Promise<Response> {
  const userId = req.headers.get("x-user-id");
  const { command } = (await req.json()) as { command: string };
  const selected = commands.find((item) => item.name === command);
  if (!userId || !selected) {
    return Response.json({ error: "unknown command" }, { status: 400 });
  }
  return Response.json(await selected.exec(userId));
}
