import express from "express";
import { pool } from "./db";

const app = express();
app.post("/x", async (req, res) => {
  const dir = String(req.query.dir);
  if (dir !== "asc" && dir !== "desc") return res.sendStatus(400);
  const { rows } = await pool.query(`SELECT * FROM t ORDER BY id ${dir}`);
  res.json(rows);
});
