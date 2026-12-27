import express from "express";
const app = express();
import knex from "knex";
const db = knex({ client: "pg" });
app.get("/s", async (req, res) => {
  res.json(await db("items").orderByRaw(req.query.sort));
});
