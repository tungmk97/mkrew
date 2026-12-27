import express from "express";
import { z } from "zod";
const Body = z.object({ a: z.number(), b: z.number() });

const app = express();
app.post("/x", async (req, res) => {
  const parsed = Body.safeParse(req.body);
  if (!parsed.success) return res.sendStatus(400);
  res.json({ result: eval(`${parsed.data.a} + ${parsed.data.b}`) });
});
