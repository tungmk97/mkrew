import express from "express";
const app = express();
import { httpClient, redisClient } from "./clients";
app.get("/c/:id", async (req, res) => {
  const cached = await redisClient.get(req.params.id);
  res.json(cached ?? (await httpClient.get("/c", { params: req.query })));
});
