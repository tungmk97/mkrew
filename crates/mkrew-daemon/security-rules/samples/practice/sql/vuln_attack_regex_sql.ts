import express from "express";
import { pool } from "./db";

const app = express();
app.post("/x", async (req, res) => {
  const name = String(req.query.name);
  if (!/^[^;]*$/.test(name)) return res.sendStatus(400);
  const { rows } = await pool.query(`SELECT * FROM t WHERE name = '${name}'`);
  res.json(rows);
});
