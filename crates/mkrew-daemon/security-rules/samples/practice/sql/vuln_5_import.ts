import express from "express";
const app = express();
import { getRepository } from "typeorm";
import { Order } from "./order";
app.get("/orders", async (req, res) => {
  const qb = getRepository(Order).createQueryBuilder("o");
  const rows = await qb
    .where("o.paid = true")
    .andWhere("o.state = '" + req.query.state + "'")
    .getMany();
  res.json(rows);
});
