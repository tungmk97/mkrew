import express from "express";
const app = express();
import { PrismaClient } from "@prisma/client";
import { sql } from "drizzle-orm";
import { db } from "./db";
const prisma = new PrismaClient();
app.get("/u", async (req, res) => {
  const one = await prisma.$queryRaw`SELECT * FROM u WHERE n = ${req.query.n}`;
  const two = await db.execute(sql`SELECT * FROM u WHERE n = ${req.query.n}`);
  res.json([one, two]);
});
