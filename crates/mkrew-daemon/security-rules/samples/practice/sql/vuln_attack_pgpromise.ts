import express from "express";
import { db } from "./db";

const app = express();
app.post("/x", async (req, res) => {
  const user = await db.oneOrNone(`SELECT * FROM users WHERE email = '${req.body.email}'`);
  res.json(user);
});
