const express = require("express");
const app = express();
const { Pool } = require("pg");
const pool = new Pool();
app.get("/u/:id", async (req, res) => {
  const text = `SELECT * FROM users WHERE id = ${req.params.id}`;
  const { rows } = await pool.query(text);
  res.json(rows);
});
