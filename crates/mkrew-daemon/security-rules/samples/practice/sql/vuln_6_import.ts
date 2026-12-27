import express from "express";
const app = express();
import mssql from "mssql";
app.get("/assets", async (req, res) => {
  const pool = await mssql.connect(process.env.DB_URL);
  const request = pool.request();
  const first = await pool.request().query(`SELECT * FROM a WHERE kind = '${req.query.kind}'`);
  res.json({ first, open: request });
});
