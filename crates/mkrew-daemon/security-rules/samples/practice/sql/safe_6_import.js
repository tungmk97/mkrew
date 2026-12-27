import express from "express";
const app = express();
import { pool } from "./db.js";
app.post("/users/find", async (req, res) => {
  const ids = req.body.ids;
  const marks = ids.map(() => "?").join(",");
  const [rows] = await pool.query(
    `SELECT * FROM users WHERE id IN (${marks})`,
    ids,
  );
  res.json(rows);
});
