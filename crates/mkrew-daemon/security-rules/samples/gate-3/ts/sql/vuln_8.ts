import express from "express";
import knex from "knex";

const db = knex({ client: "pg", connection: process.env.DATABASE_URL });
export const router = express.Router();

const FORBIDDEN = /\b(drop|delete|insert|update)\b/i;

router.get("/tickets", async (req, res) => {
  const tag = String(req.query.tag ?? "");
  if (FORBIDDEN.test(tag)) {
    return res.status(400).json({ error: "rejected" });
  }
  const tickets = await db("tickets").select("id", "subject").whereRaw(`tags @> ARRAY['${tag}']`);
  res.json(tickets);
});
