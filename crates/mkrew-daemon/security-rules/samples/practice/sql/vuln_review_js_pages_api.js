import { query } from "../../lib/db";
import mysql from "mysql2/promise";

export default async function handler(req, res) {
  const { category } = req.query;
  const connection = await mysql.createConnection(process.env.DATABASE_URL);
  const [rows] = await connection.execute("SELECT * FROM products WHERE category = '" + category + "'");
  res.status(200).json(rows);
}
