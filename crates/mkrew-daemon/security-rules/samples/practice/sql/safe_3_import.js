import express from "express";
const app = express();
import mysql from "mysql2/promise";
const pool = mysql.createPool({});
app.get("/s", async (req, res) => {
  const dir = req.query.dir === "desc" ? "DESC" : "ASC";
  const [rows] = await pool.query({ sql: `SELECT * FROM t WHERE a = ? ORDER BY id ${dir}`, values: [req.query.a] });
  res.json(rows);
});
