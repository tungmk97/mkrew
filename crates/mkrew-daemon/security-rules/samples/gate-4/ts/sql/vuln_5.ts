import express, { Request, Response } from "express";
import mysql from "mysql2/promise";

const db = mysql.createPool({ uri: process.env.MYSQL_URL });
export const tickets = express.Router();

tickets.get("/tickets/:queue", async (req: Request, res: Response) => {
  const limit = Number.parseInt(String(req.query.limit ?? "25"), 10) || 25;
  const queue = req.params.queue;
  const [rows] = await db.query(
    `SELECT id, subject FROM tickets WHERE queue = "${queue}" LIMIT ${limit}`,
  );
  res.json(rows);
});
