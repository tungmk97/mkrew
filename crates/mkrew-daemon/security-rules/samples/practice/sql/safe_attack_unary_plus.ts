import express from "express";
import { pool } from "./db";

const app = express();
app.post("/x", async (req, res) => {
  const limit = Math.min(+(req.query.limit ?? 20), 100);
  const { rows } = await pool.query(`SELECT * FROM t LIMIT ${limit}`);
  res.json(rows);
});
