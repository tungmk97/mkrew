import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const cols = ["a", "b"];
  const c = cols.includes(req.query.c) ? req.query.c : "a";
  await pool.query(`SELECT * FROM t ORDER BY ${c}`);
});
