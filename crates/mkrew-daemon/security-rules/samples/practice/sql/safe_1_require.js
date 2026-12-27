const express = require("express");
const app = express();
const { Pool } = require("pg");
const pool = new Pool();
app.get("/u/:id", async (req, res) => {
  const { rows } = await pool.query("SELECT * FROM users WHERE id = $1", [req.params.id]);
  res.json(rows);
});
