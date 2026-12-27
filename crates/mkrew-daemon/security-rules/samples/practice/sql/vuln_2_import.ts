import express from "express";
const app = express();
import { PrismaClient } from "@prisma/client";
const prisma = new PrismaClient();
app.get("/u", async (req, res) => {
  res.json(await prisma.$queryRawUnsafe("SELECT * FROM u WHERE n = '" + req.query.n + "'"));
});
