import express from "express";
import { connection } from "./db";

const app = express();
app.post("/x", async (req, res) => {
  const [rows] = await connection.promise().query(`SELECT * FROM u WHERE id = ${req.params.id}`);
  res.json(rows);
});
