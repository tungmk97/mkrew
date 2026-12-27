import express from "express";
import knex from "knex";

const db = knex({ client: "pg", connection: process.env.DATABASE_URL });
export const router = express.Router();

router.get("/tickets", async (req, res) => {
  const tag = String(req.query.tag ?? "");
  const direction = req.query.dir === "asc" ? "asc" : "desc";
  const tickets = await db("tickets")
    .select("id", "subject")
    .whereRaw("tags @> ARRAY[?]", [tag])
    .orderBy("created_at", direction);
  res.json(tickets);
});
