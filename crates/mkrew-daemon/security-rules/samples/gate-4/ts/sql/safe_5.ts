import express from "express";
import knex from "knex";

const db = knex({ client: "pg", connection: process.env.DATABASE_URL });
export const tickets = express.Router();

tickets.get("/tickets/:queue", async (req, res) => {
  const rows = await db("tickets")
    .select("id", "subject")
    .where({ queue: req.params.queue })
    .orderBy("created_at", "desc")
    .limit(25);
  res.json(rows);
});
