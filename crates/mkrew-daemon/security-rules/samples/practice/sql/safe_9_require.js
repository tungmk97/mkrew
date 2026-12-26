const express = require("express");
const app = express();
const db = require("./db");
app.get("/s", async (req, res) => {
  const parts = [];
  const args = [];
  if (req.query.a) {
    args.push(req.query.a);
    parts.push(`a = $${args.length}`);
  }
  const where = parts.length ? "WHERE " + parts.join(" AND ") : "";
  const r = await db.query(`SELECT * FROM t ${where}`, args);
  res.json(r.rows);
});
